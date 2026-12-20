# UKE Ingestor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `uke-ingestor` batch pipeline that discovers, downloads, archives, parses, diffs, and upserts every Step 3 Polish RF source into the foundation schema, with idempotent runs, history, expiration, RODO-safe amateur data, and tested fixtures.

**Architecture:** One Rust binary with a shared ingestion pipeline and one module per source family. A `Source` enum dispatches discovery; a `Snapshot` describes one raw file; the pipeline downloads or reads a fixture, archives eligible raw bytes to S3/SeaweedFS (not Amateur under the RODO exception), parses source rows into `ParsedStation`/`RegistryEntryDraft`/PKP rows, groups and merges drafts, validates them, and writes stations/channels/sources/history in a transaction. A small `core-models` extension adds GSM-R, registry drafts/keys, decimal-list parsing, and geo helpers. The CLI is one-shot (`run --source ...` or `run --all`), designed for a Coolify scheduled task; scheduling is outside the binary.

**Tech Stack:** Rust 1.99.1 (edition 2024), Tokio 1.54.1, reqwest 0.13.5 (rustls), object_store 0.14.2 (S3/SeaweedFS), SQLx 0.9.0, calamine 0.37.0 (XLSX), csv 1.4.0, zip 9.1.2, encoding_rs 0.8.42, chardetng 1.0.0, scraper 0.29.0, clap 4.6.7, anyhow 1.0.104, thiserror 2.0.21, tracing 0.1.44, chrono 0.4.45, serde 1.0.229, serde_json 1.0.154, sha2 0.11.1, hex 0.4.3, uuid 1.29.0, tempfile 3.27.0. External `pdftotext` from `poppler-utils` for PDFs.

**Spec:** `docs/superpowers/plans/2026-10-25-step2-core-models-handoff.md`, `docs/superpowers/plans/2026-10-25-rf-platform-foundation.md`, the foundation schema contract, and this plan's research section.

## Research Findings (2026-10-26)

The real current snapshots differ from the handoff's shorthand. The parser must follow these observed formats.

| Source | Dataset / page | Raw format | Observed content | Target tables |
| --- | --- | --- | --- | --- |
| RRL | dane.gov.pl dataset `1070` | ZIP containing 16 XLSX, one per region | 24 columns; header `Nr referencyjny`, `Ważna do`, `Nazwa stacji`, `Rodz stacji`, `Rodz sieci`, `Dł geo`, `Szer geo`, `R obsł`, `Lokalizacja stacji`, `ERP`, `Azymut`, `Elewacja`, `Polar`, `Zysk ant`, `H anteny`, `H terenu`, `Ch-ka poz`, `Ch-ka pion`, `Częstotliwości nadawcze`, `Częstotliwości odbiorcze`, `Szer kanałów nad`, `Szer kanałów odb`, `Operator`, `Adres operatora`; `DC` sheet alone is 60,232 rows | `stations`, `station_channels`, `station_sources` |
| Radiolinks | dataset `1066` | ZIP containing `linie_radiowe_stan_na_YYYY-MM-DD.xlsx` | Sheet `wykaz_pozwolen_na_strone_intern`; 102,186 rows; 28 columns; DMS with double apostrophe; `f [GHz]`, `Nr_kan`, `Szer_kan [MHz]`, `Polaryzacja`, `EIRP [dBm]`, `H_ant_Tx/Rx`, `Operator`, `Nr_pozw/dec`, `Rodz_dec`, `Data_wydania`, `Data_ważn_pozw/dec`; reverse AB/BA rows common | `stations` (LINK), `station_channels`, `station_sources` |
| PWP | dataset `940` | ZIP containing `Wykaz pozwolen PWP YYYY-MM-DD.xlsx` | Sheet `Arkusz1`; 4,281 rows; packed DMS; `Nr Decyzji`, `Rodzaj decyzji`, `Data wydania`, `Data ważności`, `H_ant [m npt]`, `Miejscowość`, `Kod GUS gminy`, `f nad [GHz]`, `f odb [GHz]`, `Moc_nad [dBm]`, `Promień [km]`, `Azymut sektora [°]`, `Elewacja anteny [°]` | `stations` (FB), `station_channels`, `station_sources` |
| Radio | dataset `723` | ZIP containing 7 CSV: UKF h/r, DAB h/r, longwave, mediumwave h/r | Mixed UTF-8 BOM and CP1250; 66 or 77 columns; `F [MHz]` or `F [kHz]` or `Czestotliwość środkowa [MHz]`; ERP dBW and kW; `Charakterystyka` + 36 direction columns `0°..350°`; DAB/longwave/mediumwave variants | `stations` (BROADCAST), `station_channels`, `station_sources` |
| TV | dataset `994` | ZIP containing `pozwolenia_ntc_h/r_YYYY-MM-DD.csv` | CP1250; 66 columns; `Częstotliwość środkowa [MHz]`, `Szerokość kanału [MHz]`, `System emisji` (`DVB-T2`, `5G Broadcast`), 36 direction columns | `stations` (BROADCAST), `station_channels`, `station_sources` |
| Amateur | dataset `1051` | ZIP containing `individuals`, `clubs`, `individual_devices`, `club_devices` CSV | CP1250, semicolon; individuals have callsign/category/power/city only; clubs add station lat/lng and personal applicant/enduser fields that must be ignored; devices add emission/input/output frequency/name type | `stations` (SITE/REPEATER), `station_channels`, `station_sources` |
| GSM | dataset `1075` | ZIP containing 20 XLSX, one per band | 10 columns; no frequency; `Nazwa Operatora`, `Nr Decyzji`, `Rodzaj decyzji`, `Data ważności`, DMS `Dł geogr stacji`/`Szer geogr stacji`, `Miejscowość`, `Lokalizacja`, `IdStacji`, `TERYT`; files include GSM900/1800, GSM-R, UMTS900/2100, LTE420/450/700/800/900/1800/2100/2600, 5G700/900/1800/2100/2600/3600, CDMA420 | `network_sites` |
| Airport | UKE BIP page, `stacje lotniskowe` PDF | PDF, 32 pages, 883 rows | `pdftotext -layout` table; columns frequency MHz, offset, channel width kHz, emission class, callsign, station type, purpose, packed-DMS longitude/latitude, address, document number, decision type, valid-to | `stations` (AIRPORT), `station_channels`, `station_sources` |
| Registries | UKE BIP page, 5 PDFs | PDF: aircraft 159 pages, coast 12, ship 282, radiolocation 16 | ship: valid-to/name/callsign/MMSI/ATIS; coast: document/valid-to/applicant; aircraft: document/valid-to/type/callsign/processing status/decision; rlok: valid-to/permit/user/purpose/frequency/location | `registry_entries` |
| PKP lines | PLK Regulamin sieci 2026/2027, `ZAL_1` | XLSX | 726 lines; line number, name, start point, start km, end point, end km, notes | `pkp_lines` |
| PKP GSM-R | PLK Regulamin sieci 2026/2027, `ZAL_2.3` | XLSX | 51 segments; region, line number, GSM-R baseline, start km, end km, notes | `pkp_gsm_r_segments` |

Exact discovery URLs:
- dane.gov.pl API: `https://api.dane.gov.pl/1.4/datasets/{id}/resources?page=1&per_page=100`; resource file download URL is in `data[].attributes.files[].download_url`.
- UKE BIP registry/airport page: `https://bip.uke.gov.pl/pozwolenia-radiowe/wykaz-pozwolen-radiowych-tresci/stacje-morskie-lotnicze-radiolokacyjne-i-radionawigacyjne,15.html`.
- PLK network statement page: `https://www.plk-sa.pl/klienci-i-kontrahenci/warunki-udostepniania-infrastruktury-i-regulaminy/regulamin-sieci/regulamin-sieci-2026/2027`; attachments match `ZAL_1_*.xlsx` and `ZAL_2.3_*.xlsx`.

The 2026-09-30 snapshots are the reference fixtures for expected counts. Counts may drift monthly; tests assert structural behavior and positive counts, not exact production totals.

## Global Constraints

- Batch ingestion only: no API endpoints, frontend, live workers, or watchdog. Manual Coolify deploy; no auto-deploy/webhooks/previews.
- Data cutoff: 2026-01-01. Only snapshots with `data_date >= 2026-01-01` are ingested.
- Frequencies are exact Hz as `i64`; use `core-models` parsers and never store float frequencies.
- Coordinates are WGS84 EPSG:4326. `location` may be null only when `location_precision = UNKNOWN`; packed-DMS sources use `PACKED_DMS`, city-only amateur records use `UNKNOWN` until a later geocoding pass.
- RODO: never persist amateur applicant/enduser names, streets, house numbers, or other personal data. Amateur records store callsign, city, and technical parameters only. The club CSV columns after `transmitter_power` include personal data and must be ignored except `station_city`, `lat`, and `lng` for the station; do not store street/house/number even for the station. Since the Amateur ZIP itself contains personal data, it is not archived to S3; only sanitized parsed records and provenance are stored (the RODO exception to the general raw-archive rule).
- Out of scope: APRS, Signal Wiki, Uniden, device registry dataset `53`, paid AIP, OpenRailwayMap public tiles, OpenAIP loading, community reports.
- PKP is metadata only: line names, start/end points/km, GSM-R segments; no line geometry.
- Raw snapshots are archived before parsing except Amateur, which is not archived because its ZIP contains personal data. Database writes happen only after the required archive and parse succeed.
- Runs are idempotent by `(source_type, dataset_id, snapshot_date, resource_url)`. Re-running a successful snapshot is a no-op unless `--force`. Re-running the same snapshot after a failure is allowed.
- Never delete stations, channels, sources, or history. Missing rows become `EXPIRED`; reappearing rows become `REACTIVATED`. `CONFIRMED_DEAD` is terminal across both source updates and source absence; only manual intervention may change it.
- Expiration is destructive: only the latest snapshot per `(source_type, dataset_id)` may expire rows, computed from the unfiltered discovery list before cutoff filtering. Any run using `--snapshot` is fail-closed and cannot expire rows; expiration requires a full unfiltered discovery run. It also requires a non-dry, unlimited run, non-empty prepared data, and zero skipped parse/validation issues. Empty or partially skipped parses never expire a source.
- `--fixture-dir` is local-only: it reads `manifest.json` for snapshots and files from the directory, replaces network discovery and downloads entirely, and never touches S3.
- Station `occurrence_count` is the exact-duplicate count of the selected station variant (same business key and row hash), not a sum or maximum across differing variants.
- `ingest_runs` records every run: RUNNING → SUCCEEDED/FAILED, with rows read/inserted/updated/expired and error text.
- Exact dependency pins are in Task 2. Do not add dependencies after Task 2 without a plan update.
- Tests are network-free by default. Network discovery tests use committed JSON/HTML fixtures. Database tests are `#[ignore]` and run against local PostGIS/CI.
- `cargo fmt --all --check`, `cargo clippy -p uke-ingestor --all-targets -- -D warnings`, and `cargo test --workspace` must pass before each task commit.

## Review Focus

These are the failure modes most likely to corrupt the platform. Each line is pinned to a test in the owning task.

1. **Snapshot/format drift:** real RRL/radiolink/PWP/GSM files are XLSX inside ZIPs, broadcast CSVs mix UTF-8 BOM/CP1250 and 66/77 columns, and BIP sources are PDFs. Unknown headers, missing columns, or unsupported encodings must fail loudly with the filename/row, not silently drop data. Pinned in Task 7 (`rejects_unknown_rrl_header`), Task 10 (`decodes_utf8_bom_and_cp1250`), Task 11 (`rejects_unknown_tv_header`), and Task 14 (`rejects_malformed_airport_line`).
2. **Link identity:** AB and BA radiolink rows with the same permit/frequency must become one station with one channel, and reverse rows must not create duplicate stations. Pinned in Task 8 (`reverse_radiolink_rows_collapse_to_one_station`).
3. **History/expiration:** rerunning the same snapshot must be idempotent; changed rows produce MODIFIED; missing rows produce EXPIRED; reappearing rows produce REACTIVATED; no deletes. Pinned in Task 5 (`rerun_is_idempotent`, `changed_station_writes_modified_history`, `missing_station_expires_and_readds`).
4. **RODO:** amateur club applicant/enduser names and addresses must never reach `raw` or any table. Pinned in Task 12 (`club_personal_fields_are_not_persisted`).
5. **Nullable location:** city-only amateur records and RRL rows without coordinates must be `location NULL` + `UNKNOWN`; packed-DMS sources must be `PACKED_DMS`; `EXACT`/`CITY` with null location must fail validation. Pinned in Task 7 (`rrl_missing_coordinates_are_unknown`), Task 12 (`amateur_city_only_is_unknown`), and Task 9 (`pwp_packed_dms_precision`).

---

## Architecture

### Crate layout

```text
backend/crates/uke-ingestor/
├── Cargo.toml
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli.rs
│   ├── config.rs
│   ├── error.rs
│   ├── http.rs
│   ├── dane.rs
│   ├── bip.rs
│   ├── s3.rs
│   ├── archive.rs
│   ├── pdf.rs
│   ├── common.rs
│   ├── drafts.rs
│   ├── db.rs
│   ├── pipeline.rs
│   ├── geo.rs
│   └── sources/
│       ├── mod.rs
│       ├── rrl.rs
│       ├── radiolink.rs
│       ├── pwp.rs
│       ├── broadcast.rs
│       ├── tv.rs
│       ├── amateur.rs
│       ├── gsm.rs
│       ├── airport.rs
│       ├── registry.rs
│       └── pkp.rs
└── tests/
    ├── fixtures/...
    ├── dane.rs
    ├── bip.rs
    ├── archive.rs
    ├── db.rs
    └── pipeline.rs
```

The reference seed lives at `backend/data/reference/pkp_channels.csv` (outside the crate) so the Docker build context can copy it.

### Pipeline stages

1. **Discover** — `Source::discover` returns `Vec<Snapshot>`; dane.gov.pl API, UKE BIP page, or PLK page.
2. **Deduplicate snapshots** — skip a `(source_type, dataset_id, snapshot_date, resource_url)` already SUCCEEDED unless `--force`.
3. **Fetch/archive** — download bytes (or read fixture), SHA-256, put the raw file and a manifest in S3, insert/update `ingest_runs`.
4. **Parse** — extract ZIP entries / XLSX sheets / CSV records / PDF text; map rows to `ParsedStation`, `RegistryEntryDraft`, or PKP rows; collect `ParseIssue`s with file/row context.
5. **Group/merge** — `StationAccumulator` groups by `business_key`, merges channels by `channel_key`, sets `occurrence_count` to the selected variant's exact-duplicate count, and deduplicates sources.
6. **Validate** — `StationDraft::validate`, `ChannelDraft::validate`, `NetworkSiteDraft::validate`, `RegistryEntryDraft::validate`; fail unless `--skip-invalid`.
7. **Write** — one transaction: upsert operators, stations, channels, sources, history; mark missing rows EXPIRED; update `ingest_runs` counts.
8. **Report** — print per-source counts, issues, and run ID; exit nonzero if any source failed.

### Source enum

```rust
pub enum Source {
    Rrl,
    Radiolink,
    Pwp,
    BroadcastRadio,
    BroadcastTv,
    Amateur,
    Airport,
    Gsm,
    Pkp,
    Registry,
}
```

`Source::as_str` returns `RRL`, `RADIOLINK`, `PWP`, `BROADCAST_RADIO`, `BROADCAST_TV`, `AMATEUR`, `AIRPORT`, `GSM`, `PKP`, `REGISTRY`.

`Snapshot`:

```rust
pub struct Snapshot {
    pub source: Source,
    pub dataset_id: String,
    pub snapshot_date: NaiveDate,
    pub resource_url: String,
    pub filename: String,
    pub format: String,
    pub title: String,
    pub license: String,
}
```

### CLI

```text
uke-ingestor run --source rrl --snapshot 2026-09-30 --dry-run
uke-ingestor run --all
uke-ingestor run --source radio,tv --limit 100
uke-ingestor run --source rrl --fixture-dir tests/fixtures --force
uke-ingestor sources
uke-ingestor seed-reference --file data/reference/pkp_channels.csv
```

`--all` and `--source` are mutually exclusive. `--dry-run` fetches/parses/validates but does not write DB or S3. `--limit N` stops after N source rows and disables expiration. `--fixture-dir` reads `manifest.json` from the directory and uses it instead of network discovery and downloads. `--skip-invalid` continues after validation/parse issues (up to 100 reported); default fails.

### S3 layout

```text
s3://rf-raw/uke/{source}/{dataset_id}/{snapshot_date}/{sha256}-{filename}
s3://rf-raw/uke/{source}/{dataset_id}/{snapshot_date}/{sha256}-{filename}.manifest.json
```

The manifest contains `source`, `dataset_id`, `snapshot_date`, `resource_url`, `filename`, `sha256`, `size`, `content_type`, `retrieved_at`, `license`.

---

## Task 1: core-models Step 3 support types

**Files:**
- Modify: `backend/crates/core-models/src/enums.rs`
- Modify: `backend/crates/core-models/src/error.rs`
- Modify: `backend/crates/core-models/src/lib.rs`
- Modify: `backend/crates/core-models/src/keys.rs`
- Create: `backend/crates/core-models/src/models/registry.rs`
- Modify: `backend/crates/core-models/src/models/mod.rs`
- Create: `backend/crates/core-models/src/geo.rs`
- Create: `backend/crates/core-models/src/numbers.rs`
- Test: `backend/crates/core-models/tests/registry_models.rs`
- Test: `backend/crates/core-models/tests/numbers.rs`
- Test: `backend/crates/core-models/tests/geo.rs`
- Test: extend `backend/crates/core-models/tests/enums.rs`, `tests/keys.rs`

**Interfaces:**
- Consumes: existing enums, models, key helpers.
- Produces: `NetworkType::GsmR`; `RegistryType`; `RegistryEntryDraft`; `registry_entry_business_key`; `registry_entry_row_hash`; `parse_decimal_list`; `haversine_km`; `initial_bearing_deg`.

- [ ] **Step 1: Write failing tests**

`tests/numbers.rs`:

```rust
use core_models::numbers::parse_decimal_list;

#[test]
fn parses_comma_and_dot_lists() {
    assert_eq!(parse_decimal_list("12,50, 12,50").unwrap(), vec![12.5, 12.5]);
    assert_eq!(parse_decimal_list("5.0; 7.0\n9.0").unwrap(), vec![5.0, 7.0, 9.0]);
    assert_eq!(parse_decimal_list("  ").unwrap(), Vec::<f64>::new());
    assert!(parse_decimal_list("12,5,x").is_err());
}
```

`tests/geo.rs`:

```rust
use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};

#[test]
fn computes_warsaw_krakow_distance_and_bearing() {
    let warsaw = Coordinate::new(52.2297, 21.0122).unwrap();
    let krakow = Coordinate::new(50.0647, 19.9450).unwrap();
    let km = haversine_km(warsaw, krakow);
    assert!((km - 252.0).abs() < 3.0, "km={km}");
    let bearing = initial_bearing_deg(warsaw, krakow);
    assert!((190.0..230.0).contains(&bearing), "bearing={bearing}");
}

#[test]
fn same_point_is_zero_distance_and_bearing_is_finite() {
    let a = Coordinate::new(52.0, 21.0).unwrap();
    assert_eq!(haversine_km(a, a), 0.0);
    assert!(initial_bearing_deg(a, a).is_finite());
}
```

`tests/registry_models.rs`:

```rust
use core_models::enums::{RegistryType, SourceType, StationStatus};
use core_models::keys::{registry_entry_business_key, registry_entry_row_hash};
use core_models::models::RegistryEntryDraft;

fn ship() -> RegistryEntryDraft {
    let mut r = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    r.permit_number = Some("SHIP-1".into());
    r.name = Some("PAS-74".into());
    r.callsign = Some("SPG4490".into());
    r.mmsi = Some("261032820".into());
    r.valid_to = Some(chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap());
    r
}

#[test]
fn registry_defaults_and_validation() {
    let r = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    assert_eq!(r.status, StationStatus::Active);
    assert!(r.validate().is_ok());

    let mut bad = r.clone();
    bad.frequency_min_hz = Some(200);
    bad.frequency_max_hz = Some(100);
    assert!(bad.validate().is_err());
}

#[test]
fn registry_keys_are_stable_and_identity_sensitive() {
    let a = ship();
    let mut b = a.clone();
    b.name = Some("  pas-74 ".into());
    b.callsign = Some("spg4490".into());
    assert_eq!(registry_entry_business_key(&a), registry_entry_business_key(&b));
    assert_eq!(registry_entry_row_hash(&a), registry_entry_row_hash(&b));

    let mut c = a.clone();
    c.callsign = Some("SPG0000".into());
    assert_ne!(registry_entry_business_key(&a), registry_entry_business_key(&c));
}

#[test]
fn registry_hashes_are_64_lowercase_hex() {
    let key = registry_entry_business_key(&ship());
    assert_eq!(key.len(), 64);
    assert!(key.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
}
```

Extend `tests/enums.rs` with `assert_eq!(NetworkType::GsmR.as_str(), "GSM-R");` and `RegistryType` round-trip.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p core-models --test numbers --test geo --test registry_models`

Expected: compile errors for missing modules/types.

- [ ] **Step 3: Implement**

- Add `NetworkType::GsmR => "GSM-R"`.
- Add `RegistryType` enum with the five database values.
- Add `ParseError::InvalidNumberList(String)`.
- Add `numbers::parse_decimal_list`: split on `;`, `|`, newline, and comma+whitespace; accept comma or dot decimals; trim; empty input → empty vector; invalid token → `InvalidNumberList`.
- Add `geo::haversine_km` (Earth radius 6371.0088 km) and `geo::initial_bearing_deg` (0..360, `atan2` formula, normalize negative).
- Add `RegistryEntryDraft` fields exactly as the `registry_entries` schema: `registry_type`, `permit_number`, `name`, `callsign`, `mmsi`, `atis`, `aircraft_type`, `frequency_min_hz`, `frequency_max_hz`, `location_name`, `status`, `valid_to`, `source_type`, `source_dataset`, `source_file`, `source_url`, `source_license`, `retrieved_at`. Constructor defaults: status Active, all Options None. Validate: frequency range if both present.
- Add `registry_entry_business_key` fields: registry_type, normalized permit, name, callsign (uppercase), mmsi, atis, aircraft_type, frequency_min_hz, frequency_max_hz, normalized location_name, source_type.
- Add `registry_entry_row_hash` fields: all business-key fields plus status and valid_to. Use the same `serde_json::to_vec(Vec<Option<String>>)` + SHA-256 helper as `keys.rs`.
- Re-export from `models/mod.rs` and `lib.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p core-models`

Expected: all existing 94 tests plus the new tests pass; golden hashes unchanged.

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p core-models --all-targets -- -D warnings
git add backend/crates/core-models
git commit -m "feat: add ingestor support types to core models"
```

---

## Task 2: Ingestor crate foundation

**Files:**
- Modify: `backend/crates/uke-ingestor/Cargo.toml`
- Create: `backend/crates/uke-ingestor/src/lib.rs`
- Create: `backend/crates/uke-ingestor/src/main.rs` (replace `fn main() {}`)
- Create: `backend/crates/uke-ingestor/src/cli.rs`
- Create: `backend/crates/uke-ingestor/src/config.rs`
- Create: `backend/crates/uke-ingestor/src/error.rs`
- Create: `backend/crates/uke-ingestor/src/sources/mod.rs`
- Test: `backend/crates/uke-ingestor/tests/cli.rs`

**Interfaces:**
- Produces: `Config`, `IngestError`, `Result`, `Cli`, `Command`, `RunArgs`, `Source`.

- [ ] **Step 1: Write failing CLI/config tests**

`tests/cli.rs`:

```rust
use clap::Parser;
use uke_ingestor::cli::{Cli, Command};

#[test]
fn parses_run_all() {
    let cli = Cli::try_parse_from(["uke-ingestor", "run", "--all"]).unwrap();
    match cli.command {
        Command::Run(args) => assert!(args.all),
        _ => panic!("expected run"),
    }
}

#[test]
fn rejects_all_with_source() {
    assert!(Cli::try_parse_from(["uke-ingestor", "run", "--all", "--source", "rrl"]).is_err());
}

#[test]
fn parses_source_list_and_limit() {
    let cli = Cli::try_parse_from([
        "uke-ingestor", "run", "--source", "rrl,radio", "--limit", "10", "--dry-run",
    ])
    .unwrap();
    match cli.command {
        Command::Run(args) => {
            assert_eq!(args.limit, Some(10));
            assert!(args.dry_run);
        }
        _ => panic!("expected run"),
    }
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test cli`

Expected: compile error because the lib and modules do not exist.

- [ ] **Step 3: Implement the crate foundation**

`Cargo.toml`:

```toml
[lib]
name = "uke_ingestor"
path = "src/lib.rs"

[[bin]]
name = "uke-ingestor"
path = "src/main.rs"

[dependencies]
anyhow = "1.0.104"
bytes = "1.12.1"
calamine = { version = "0.37.0", features = ["dates"] }
chardetng = "1.0.0"
chrono = { version = "0.4.45", features = ["serde"] }
clap = { version = "4.6.7", features = ["derive"] }
core-models = { path = "../core-models" }
csv = "1.4.0"
dotenvy = "0.15.7"
encoding_rs = "0.8.42"
hex = "0.4.3"
object_store = { version = "0.14.2", default-features = false, features = ["aws"] }
reqwest = { version = "0.13.5", default-features = false, features = ["rustls", "json", "gzip", "brotli", "charset"] }
scraper = "0.29.0"
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
sha2 = "0.11.1"
sqlx = { version = "0.9.0", features = ["runtime-tokio", "tls-rustls", "postgres", "chrono", "uuid", "json", "migrate", "macros"] }
tempfile = "3.27.0"
thiserror = "2.0.21"
tokio = { version = "1.54.1", features = ["macros", "rt-multi-thread", "fs", "process", "time", "signal"] }
tracing = "0.1.44"
tracing-subscriber = { version = "0.3.23", features = ["env-filter"] }
uuid = { version = "1.29.0", features = ["v4", "serde"] }
zip = "9.1.2"

[dev-dependencies]
rust_xlsxwriter = "0.101.0"
```

`Config` reads: `DATABASE_URL`, `S3_ENDPOINT`, `S3_REGION`, `S3_ACCESS_KEY`, `S3_SECRET_KEY`, `S3_BUCKET`; defaults: `INGEST_USER_AGENT=rf-platform-uke-ingestor/0.1`, `INGEST_HTTP_TIMEOUT_SECS=60`, `INGEST_MAX_RETRIES=3`, `INGEST_CUTOFF=2026-01-01`, `INGEST_TEMP_DIR` under the system temp dir. Provide `Config::from_lookup(F: Fn(&str) -> Option<String>)` so tests do not mutate process env.

`Source` enum with `as_str`, `from_arg`, `all`, `dane_dataset_id`, and clap `ValueEnum` for `SourceArg` (Rrl, Radiolink, Pwp, Radio, Tv, Amateur, Airport, Gsm, Pkp, Registry). `RunArgs` has `source: Vec<SourceArg>`, `all`, `snapshot`, `dry_run`, `force`, `limit`, `fixture_dir`, `skip_invalid`, `fail_fast`.

`main.rs` initializes `dotenvy::dotenv()`, `tracing_subscriber::fmt().with_env_filter(...)`, parses `Cli`, builds `Config`, and dispatches; `sources` prints the source/dataset table; `seed-reference` is a stub returning `IngestError::Config("not implemented yet")` until Task 16. `lib.rs` declares only the modules created in this task (`cli`, `config`, `error`, `sources`); each later task adds its own `pub mod` to `lib.rs` or `sources/mod.rs`.

- [ ] **Step 4: Run tests and build**

Run: `cargo test -p uke-ingestor --test cli && cargo build -p uke-ingestor`

Expected: pass/build.

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/Cargo.lock backend/crates/uke-ingestor
git commit -m "feat: scaffold uke ingestor crate"
```

---

## Task 3: HTTP, dane.gov.pl discovery, S3 archive, ingest runs

**Files:**
- Create: `backend/crates/uke-ingestor/src/http.rs`
- Create: `backend/crates/uke-ingestor/src/dane.rs`
- Create: `backend/crates/uke-ingestor/src/s3.rs`
- Create: `backend/crates/uke-ingestor/src/archive.rs`
- Test: `backend/crates/uke-ingestor/tests/dane.rs`
- Test: `backend/crates/uke-ingestor/tests/archive.rs`
- Test: `backend/crates/uke-ingestor/tests/s3.rs`
- Fixture: `backend/crates/uke-ingestor/tests/fixtures/dane/resources.json`

> **Closure note (updated):** public uncached `HttpClient::get_bytes(&str)` and
> `HttpClient::get_text(&str)` were removed in closure. All HTTP now uses the
> cache-aware `get_cached_bytes`/`get_cached_bytes_force` flow with `with_pool`,
> `commit_cached_success`, `record_processing_error`, and `record_cache_error`;
> see [`worker-http-cache.md`](../../runbooks/worker-http-cache.md). The Task 3
> implementation bullets below are historical and must not reintroduce those
> public uncached helpers.

**Interfaces:**
- `HttpClient::new(&Config)`; public uncached `get_bytes`/`get_text` were removed in closure (see closure note above).
- `DaneClient::discover(source: Source, cutoff: NaiveDate, snapshot: Option<NaiveDate>) -> Result<Vec<Snapshot>>`; `Source::dane_dataset_id()` returns `1070`, `1066`, `940`, `723`, `994`, `1051`, or `1075`.
- `RawStore::from_config(&Config)`, `put_raw(&Snapshot, Bytes) -> Result<String>`, `get_raw(&str) -> Result<Bytes>`, `put_manifest(...)`.
- `RawArchive { snapshot, bytes, sha256, files: Vec<RawFile> }`, `RawFile { name, bytes }`, `RawArchive::from_bytes(&Snapshot, Bytes)`; `extract_zip` and `single_file`.
- `sha256_hex`.

- [ ] **Step 1: Write failing tests**

`tests/dane.rs` uses the fixture JSON (three resources: 2025-12-30, 2026-01-15, 2026-09-30) and asserts:
- cutoff 2026-01-01 selects 2026-09-30;
- `snapshot: Some(2026-01-15)` selects that date;
- pre-cutoff-only input returns an empty vector;
- missing `download_url` is skipped.

`tests/archive.rs`:
- A ZIP with two files yields two `RawFile`s in name order.
- A single CSV yields one file named from the snapshot.
- `sha256_hex(b"abc")` equals the known SHA-256.

`tests/s3.rs`:
- Build `RawStore` over `object_store::memory::InMemory`; `put_raw` returns `uke/.../{sha}-{filename}`; `get_raw` round-trips; manifest JSON contains the source/date/sha.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test dane --test archive --test s3`

Expected: compile errors.

- [ ] **Step 3: Implement**

- `HttpClient` (historical; public uncached `get_bytes`/`get_text` were removed in closure — see closure note above): `reqwest::Client::builder().user_agent(...).timeout(...).build()`; request helper retries `max_retries` with 1s/2s/4s backoff; non-success status → `IngestError::Http` with status/url; text decoding (dane.gov.pl/PLK HTML) uses UTF-8 and falls back to `encoding_rs` if needed.
- `DaneClient`: GET the resources endpoint with `per_page=100`; deserialize JSON:API; filter `data_date >= cutoff`; if `snapshot` is set, require exact date; choose the resource with max `(data_date, id_numeric)`; choose the first file with a `download_url`; because the dane.gov.pl download URL ends in `/file`, derive `filename = format!("{dataset_id}-{resource_id}.{format}")` (default `zip`); return one `Snapshot` with `license = "CC BY 4.0"`.
- `RawStore`: `AmazonS3Builder::new().with_bucket_name(...).with_region(...).with_access_key_id(...).with_secret_access_key(...).with_endpoint(...).with_allow_http(endpoint.starts_with("http://")).build()`; wrap in `Arc<dyn ObjectStore>`. Key uses `Source::as_str`, dataset id, date, sha, sanitized filename. Manifest is a JSON object.
- `RawArchive`: compute SHA-256; if ZIP, `zip::ZipArchive` and collect entries in name order; if not ZIP, one `RawFile` with the snapshot filename. Reject empty archives.
- Add `db::start_run/finish_run/fail_run/find_successful_run` in Task 5; Task 3 only needs `Snapshot`/archive/S3.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test dane --test archive --test s3`

Expected: pass.

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: add dane.gov.pl discovery and raw archive"
```

---

## Task 4: UKE BIP and PLK discovery

**Files:**
- Create: `backend/crates/uke-ingestor/src/bip.rs`
- Test: `backend/crates/uke-ingestor/tests/bip.rs`
- Fixtures: `tests/fixtures/bip/uke_page.html`, `tests/fixtures/bip/plk_page.html`

**Interfaces:**
- `UkeBipClient::discover(&HttpClient) -> Result<Vec<Snapshot>>` returns AIRPORT, REGISTRY ship/coast/aircraft/rlok snapshots.
- `PlkClient::discover(&HttpClient) -> Result<Vec<Snapshot>>` returns PKP_LINES and PKP_GSM_R snapshots.
- `Snapshot.dataset_id` values: `BIP_AIRPORT`, `BIP_SHIP`, `BIP_COAST`, `BIP_AIRCRAFT`, `BIP_RLOC`, `PKP_LINES`, `PKP_GSM_R`.

- [ ] **Step 1: Write failing tests**

Fixture HTML contains:
- UKE: links `stacje_lotniskowe_stan_na_24.08.2026_r..pdf`, `statkowe_10_2026.pdf`, `nadbrzezne_10_2026.pdf`, `stacje_pokladowe_stan_na_24.08.2026_r..pdf`, `wykaz_pozwolen_rlok_09.2026.pdf`.
- PLK: links `ZAL_1_Reg_26-27_v22_publ.xlsx` and `ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx`, plus a page date `Data wydruku / Print Date: 08.10.2026`.

Assert:
- UKE returns five snapshots with correct `dataset_id`, dates (`2026-08-24`, `2026-10-01`, `2026-09-01`), and absolute URLs.
- PLK returns two snapshots with `dataset_id` PKP_LINES/PKP_GSM_R, date `2026-10-08`, and the exact filenames.
- A page with no matching links returns an empty vector.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test bip`

- [ ] **Step 3: Implement**

- Use `scraper::Html::parse_document`, select `a[href]`, read `href` and text.
- UKE classification by lowercase link text/filename: `stacje lotniskowe` → AIRPORT; `stacje pokladowe` → BIP_AIRCRAFT; `nadbrzezne` → BIP_COAST; `statkowe` → BIP_SHIP; `rlok` → BIP_RLOC. Parse date from `stan na DD.MM.YYYY`, `MM YYYY`, or `MM.YYYY`; fallback to the page's last-modified date or `Utc::now().date_naive()`.
- PLK select links whose path contains `/Regulamin_sieci_2026-2027/` and `ZAL_1_` or `ZAL_2.3_`; if multiple, choose the highest `v.N` in the path, then the last. Return `PKP_LINES` before `PKP_GSM_R` so the segment FK resolves. Parse `Data wydruku` / `Print Date: DD.MM.YYYY`; fallback to `Stan na dzień`; fallback today.
- License: `UKE BIP` for BIP, `PLK` for PKP.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test bip`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: discover uke bip and plk snapshots"
```

---

## Task 5: Database writer, history, expiration

**Files:**
- Create: `backend/crates/uke-ingestor/src/drafts.rs` (shared row/draft types; Task 6 extends it)
- Create: `backend/crates/uke-ingestor/src/db.rs`
- Test: `backend/crates/uke-ingestor/tests/db.rs`

**Interfaces:**
- `ParsedStation { station: StationDraft, sources: Vec<SourceDraft> }`; `ParseIssue { file: String, row: usize, message: String }`; `RunCounts { rows_read, inserted, updated, expired }`.
- `PkpLineRow`, `PkpGsmRRow`, `ReferenceChannelRow` (plain structs with the schema fields).
- `DbWriter::new(PgPool)`.
- `start_run(&Snapshot) -> Result<i64>`; `set_file_sha256(run_id, &str) -> Result<()>`; `finish_run(run_id, RunCounts) -> Result<()>`; `fail_run(run_id, &str) -> Result<()>`; `find_successful_run(&Snapshot) -> Result<Option<i64>>`.
- `write_stations(&mut self, snapshot, run_id, Vec<ParsedStation>, expire: bool) -> Result<RunCounts>`.
- `write_network_sites(&mut self, snapshot, run_id, Vec<NetworkSiteDraft>, expire: bool) -> Result<RunCounts>`.
- `write_registry(&mut self, snapshot, run_id, Vec<RegistryEntryDraft>) -> Result<RunCounts>`.
- `write_pkp_lines(&mut self, snapshot, run_id, Vec<PkpLineRow>) -> Result<RunCounts>`.
- `write_pkp_gsm_r(&mut self, snapshot, run_id, Vec<PkpGsmRRow>) -> Result<RunCounts>`.
- `write_reference_channels(&mut self, snapshot, run_id, Vec<ReferenceChannelRow>) -> Result<RunCounts>`.

- [ ] **Step 1: Write failing DB tests (`#[ignore]`)**

`tests/db.rs` uses `#[sqlx::test(migrations = "../../migrations")]` and a helper `parsed_station(name)`:
- `inserts_new_station_and_created_history`: one station/channel/source → station row, channel row, `station_history` action CREATED, `ingest_runs` counts inserted 1.
- `rerun_is_idempotent`: write same snapshot twice → one station, one channel, one source, second run inserted 0/updated 0; occurrence_count preserved.
- `changed_station_writes_modified_history`: change station_name and frequency → action MODIFIED, `diff` contains `station_name`; channel updated.
- `missing_station_expires_and_readds`: write station, then write empty set with `expire=true` → status EXPIRED, history EXPIRED; write it again → REACTIVATED.
- `reverse_radiolink_sources_do_not_duplicate`: one station with two source drafts (same station/channel) → one station, one channel, two source rows.
- `registry_upsert_is_idempotent`: same registry entry twice → one row, no duplicate.
- `pkp_lines_and_segments_upsert`: lines then segments; segment FK resolves; rerun updates no duplicates.

- [ ] **Step 2: Run tests to verify they fail**

Run: `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform cargo test -p uke-ingestor --test db -- --ignored`

Expected: compile error; later, failing assertions.

- [ ] **Step 3: Implement**

**Run lifecycle:**

```sql
INSERT INTO ingest_runs (source_type, dataset_id, snapshot_date, resource_url, status)
VALUES ($1,$2,$3,$4,'RUNNING') RETURNING id;

UPDATE ingest_runs SET file_sha256=$2 WHERE id=$1;

UPDATE ingest_runs SET status='SUCCEEDED', rows_read=$2, rows_inserted=$3,
  rows_updated=$4, rows_expired=$5, finished_at=now() WHERE id=$1;

UPDATE ingest_runs SET status='FAILED', error=$2, finished_at=now() WHERE id=$1;
```

`find_successful_run` matches `source_type`, `dataset_id`, `snapshot_date`, `resource_url`, `status='SUCCEEDED'`. `set_file_sha256` is called immediately after download/hash.

**Operators:** cache `HashMap<String, i32>` keyed by the trimmed source name; `name = operator_name.trim()`, `normalized_name = normalize_text(name)`; `INSERT INTO operators (name, normalized_name, category) VALUES ($1,$2,'other') ON CONFLICT (name) DO UPDATE SET normalized_name=EXCLUDED.normalized_name RETURNING id`. Empty names are skipped (`operator_id = NULL`).

**Stations:** for each parsed station, compute `business_key`, select `id,row_hash,status` by business_key. If the existing status is `CONFIRMED_DEAD`, write an effective clone with station and channel statuses set to `CONFIRMED_DEAD`, while allowing technical fields to update. If absent, insert all station columns and history CREATED. If present and row_hash equal, update `last_seen_snapshot`, `last_confirmed_at`, `occurrence_count`, `retrieved_at`; if status EXPIRED, set ACTIVE and history REACTIVATED. If row_hash differs, compute before/after JSON, update all station columns, insert history MODIFIED with `diff`. The before/after JSON includes station fields and channels.

Station column mapping: `operator_id = upsert_operator(operator_name)`; `location = ST_SetSRID(ST_MakePoint(lon, lat), 4326)::geography` (and the same for `point_b_location`); `business_key`/`row_hash` from `core_models::keys`; `first_seen_snapshot = COALESCE(existing.first_seen_snapshot, snapshot)`; `last_seen_snapshot = snapshot`; `last_confirmed_at = now()`; `retrieved_at` from the draft; `occurrence_count` from the accumulator; all other columns map one-to-one from `StationDraft`/`ChannelDraft`. The `station_channels` insert maps every `ChannelDraft` field plus `station_id`, `row_hash`, and `last_seen_snapshot`.

**Channels:** for each channel, `INSERT ... ON CONFLICT (station_id, channel_key) DO UPDATE SET row_hash=EXCLUDED.row_hash, ...`. Mark channels not in the current station's channel set `EXPIRED` when `expire` is true. `last_seen_snapshot` = snapshot on every seen channel.

**Sources:** `INSERT ... ON CONFLICT DO NOTHING`, then `UPDATE station_sources SET occurrence_count=$1, raw=$2, retrieved_at=$3 WHERE source_type=$4 AND COALESCE(source_record_id, '')=$5 AND row_hash=$6`. This avoids relying on expression-index inference for the `COALESCE` unique index. The station_id is the upserted station.

**Expiration:** use a temporary table `ingest_seen_stations(business_key char(64) PRIMARY KEY)`; insert every seen key. After all writes, for `stations` with `source_type = $1`, `status NOT IN ('EXPIRED', 'CONFIRMED_DEAD')`, `last_seen_snapshot <= $snapshot` (or null), and not in the temp table, set `status='EXPIRED'`, set their channels EXPIRED, reload the station state from the database, and insert history EXPIRED with that before/after (so the history shows the expired channel statuses). `CONFIRMED_DEAD` is terminal across source updates and absence. Do this only when `expire` is true. Expiration requires all of: the run is not dry-run and `--limit` is not set; no `--snapshot` filter is set; the snapshot is the true latest date for its `(source_type, dataset_id)` computed from unfiltered discovery; the prepared data for the relevant variant is non-empty; and no parse/validation issue was skipped. A backfill using `--snapshot`, an empty parse, or a partially skipped parse never expires a source.

**History JSON:** `station_to_json` includes `business_key`, `source_type`, `source_record_id`, `permit_number`, `permit_status`, `operator_name`, `station_name`, `station_kind`, `network_type`, location `{lat,lon}`, `location_name`, `location_precision`, `teryt_code`, `coverage_radius_km`, `point_b_location`, `link_group_key`, `link_length_km`, `link_bearing_deg`, `callsign`, `status`, `valid_from`, `valid_to`, `data_quality`, `occurrence_count`, and channels as an array of `{channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, modulation, is_digital, modulation_source, erp_dbw, erp_watts, eirp_dbm, antenna_height_agl, azimuth_deg, elevation_deg, antenna_gain_db, polarization, channel_role, status, valid_from, valid_to}`. `diff` is an object of changed top-level fields plus `channels.added`/`channels.removed`/`channels.changed` channel keys.

**Network sites:** upsert by `business_key`, update fields/row_hash/last_seen; when `expire` is true, mark GSM sites with `last_seen_snapshot <= snapshot` not in the seen temp table `EXPIRED` (no history table).

**Registry entries:** upsert by `business_key`; update all fields, `row_hash`; no history table and no removal tracking because `registry_entries` has no `last_seen_snapshot`; set `status = EXPIRED` when `valid_to < snapshot`. **PKP lines:** upsert by `line_number`; **PKP segments:** upsert by `(line_number, region, start_km, end_km)`; **reference channels:** upsert by `(channel_group, channel_name, freq_hz)`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `DATABASE_URL=... cargo test -p uke-ingestor --test db -- --ignored`

Expected: all pass; run twice to confirm idempotency.

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: add idempotent station writer and history"
```

---

## Task 6: Source I/O helpers, accumulator, pipeline, CLI run

**Files:**
- Create: `backend/crates/uke-ingestor/src/common.rs`
- Create: `backend/crates/uke-ingestor/src/pdf.rs`
- Create: `backend/crates/uke-ingestor/src/drafts.rs`
- Create: `backend/crates/uke-ingestor/src/pipeline.rs`
- Modify: `backend/crates/uke-ingestor/src/lib.rs`
- Modify: `backend/crates/uke-ingestor/src/main.rs`
- Modify: `backend/crates/uke-ingestor/src/sources/mod.rs`
- Test: `backend/crates/uke-ingestor/tests/common.rs`
- Test: `backend/crates/uke-ingestor/tests/drafts.rs`
- Test: `backend/crates/uke-ingestor/tests/pipeline.rs`

**Interfaces:**
- `read_csv_table(bytes) -> Result<CsvTable>`; `CsvTable { headers: Vec<String>, rows: Vec<Vec<String>> }`; encoding detection and delimiter detection.
- `read_xlsx_sheet(bytes) -> Result<Vec<Vec<Cell>>>` (raw rows, all sheets or a named sheet); `read_xlsx_table(bytes) -> Result<XlsxTable>` for header-on-row-1 sources; `XlsxTable { headers: Vec<String>, rows: Vec<HashMap<String, Cell>> }`; header normalization.
- `Cell` with `as_string`, `as_f64`, `as_date`, `is_blank`.
- `ParsedStation` is defined in Task 5 `drafts.rs`; Task 6 extends that file with `StationAccumulator`.
- `ParsedData` enum: `Stations(Vec<ParsedStation>)`, `NetworkSites(Vec<NetworkSiteDraft>)`, `Registry(Vec<RegistryEntryDraft>)`, `PkpLines(Vec<PkpLineRow>)`, `PkpGsmR(Vec<PkpGsmRRow>)`, `Reference(Vec<ReferenceChannelRow>)`.
- `ParseResult { data: ParsedData, rows_read: usize, issues: Vec<ParseIssue> }`.
- `StationAccumulator::add(ParsedStation)` and `finish() -> Vec<ParsedStation>`.
- `IngestContext`; `run_parsed(ctx, snapshot, ParseResult) -> Result<RunCounts>` (the test seam and shared write path), `run_source`, `run_all`, and public `run_snapshots(ctx, Vec<Snapshot>)` used by acceptance tests.
- `load_fixture_snapshots(fixture_dir) -> Result<Vec<Snapshot>>` reads `manifest.json`; fixture mode skips discovery and S3 entirely.

- [ ] **Step 1: Write failing tests**

`tests/common.rs`:
- UTF-8 BOM CSV with `;` delimiter decodes Polish text; CP1250 CSV decodes `Łódź`; comma-delimited CSV works.
- Unknown delimiter returns an error.
- XLSX built with `rust_xlsxwriter` (headers + two rows) parses strings, numbers, and Excel dates; header whitespace/newlines normalize (`"Data\nważności"` → `"data ważności"`).
- `pdf::parse_text` is tested with a text fixture; `pdftotext` invocation is an ignored integration test.

`tests/drafts.rs`:
- Two identical station drafts → one output, `occurrence_count == 2`.
- Same business key with different channels → one output with both channels; `occurrence_count == 1`.
- Two distinct variants each repeated twice → one output; `occurrence_count` is the selected variant's count (2), not the sum (4) or a maximum.
- Same channel_key with different row hashes → one channel; later `valid_to` wins; conflict count 1.
- Source drafts with same identity/raw → one source with occurrence_count 2.

`tests/pipeline.rs`:
- A pre-built `ParseResult` with two station drafts passed to `run_parsed` with `dry_run=true` produces counts and no DB writes.
- `--limit 1` reads one row and disables expiration.
- A validation error fails unless `skip_invalid`.
- Expiration gating: empty data, skipped issues, dry runs, limits, `--snapshot` runs, and non-latest snapshots all disable expiration; latest dates are computed per `(source, dataset_id)` before cutoff filtering.
- Fixture mode: `load_fixture_snapshots` reads `manifest.json`, rejects unknown sources, and `run_source` reaches parsing without calling discovery.
- `run_source`/`run_all` dispatch remains a thin wrapper; their success path is exercised by Task 17/18 once parser modules exist. A non-dry-run `run_parsed` DB test verifies the shared write seam.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test common --test drafts --test pipeline`

- [ ] **Step 3: Implement**

**Encoding:** `decode_text(bytes)` — if UTF-8 BOM or `std::str::from_utf8` succeeds, use UTF-8 (strip BOM); else `chardetng::EncodingDetector::guess` and `encoding_rs` decode. Delimiter: count `;` vs `,` in the first non-empty line; choose the higher count; if both zero, error.

**XLSX:** `calamine::open_workbook_auto_from_rs(Cursor::new(bytes))`; expose `read_xlsx_sheet(bytes)` returning raw rows (and a `sheet_name` variant for PKP) and `read_xlsx_table(bytes)` for sources whose header is row 1. `read_xlsx_table` finds the first row with at least 3 non-empty cells as the header, normalizes headers (`trim`, collapse whitespace, lowercase, remove newlines), builds a map header→cell for each data row, and skips blank rows. `Cell` wraps `calamine::Data`; `as_date` uses `as_datetime()` (calamine `dates` feature) and falls back to `parse_date` for strings; `as_f64` handles floats/ints/strings with comma/dot.

**PDF:** `extract_text(bytes) -> Result<String>` runs `pdftotext -layout -enc UTF-8 - -` with bytes on stdin; if `pdftotext` is missing, return a clear `IngestError::Pdf`. `parse_text` is pure and testable.

**Accumulator:** group by `business_key`; per group keep `occurrence_by_row_hash: HashMap<String,u32>`, `channels: HashMap<String,ChannelDraft>`, `sources: Vec<SourceDraft>`, and the latest station metadata (by `valid_to`, then `last_seen_snapshot`, then input order). Exact duplicate station row hashes increment occurrence; different row hashes merge channels. Channel conflicts: if same `channel_key` and different `channel_row_hash`, choose the channel with the later `valid_to`/`last_seen_snapshot` and increment a conflict counter. After merging, sort channels by `channel_key`, set `occurrence_count` to the selected metadata variant's exact-duplicate count (min 1) — not a sum or maximum across different row hashes — recompute row hash only when writing (not stored). `deduplicate_sources` per station.

**Pipeline:** `run_source`:
1. When `--fixture-dir` is set, load `fixture-dir/manifest.json` with `load_fixture_snapshots` and filter it by source; otherwise `source.discover(ctx)`. Fixture mode never performs discovery or S3 access.
2. Compute the true latest snapshot date per `(source, dataset_id)` from the unfiltered list; then filter by `snapshot`/cutoff; sort by date.
3. For each snapshot: check successful run; if not dry-run, `start_run`; fetch (`fixture_dir` or HTTP); compute SHA; `set_file_sha256`; archive unless dry-run, fixture mode, or the source forbids raw archival (Amateur); parse; validate; accumulate; write (unless dry-run); `finish_run`; on any error `fail_run` and propagate.
4. `run_all` iterates all sources; collects `SourceReport { source, snapshots, rows_read, inserted, updated, expired, issues, error }`; exit nonzero if any error.

`source.parse` dispatch is a `match` over `Source`; parser modules implement `pub fn parse(archive, ctx) -> Result<ParseResult>`. The pipeline matches `ParseResult.data`:
- `Stations` → `StationAccumulator` + `write_stations`.
- `NetworkSites` → `deduplicate_network_sites` + `write_network_sites`.
- `Registry` → deduplicate by `registry_entry_business_key` + `write_registry`.
- `PkpLines` / `PkpGsmR` / `Reference` → the corresponding writer.

Expiration is passed to `write_stations`/`write_network_sites` only when all of these hold: the run is not dry-run and has no `--limit`; the snapshot is the latest for its `(source, dataset_id)` in the unfiltered discovery list; the prepared variant is non-empty; and no parse/validation issue was skipped. An empty or partially skipped parse therefore never expires a source.

`run_parsed(ctx, snapshot, parsed)` is the public shared validation/accumulation/write path and the unit-test seam; it honors `dry_run`, `limit`, `skip_invalid`, and expiration gating. `run_source` fetches/parses and calls the same inner `run_parsed_in_run` with the latest-snapshot candidate, so production and tests share one write path. `run_snapshots(ctx, snapshots)` is public for the acceptance test and processes a pre-built snapshot list without discovery.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test common --test drafts --test pipeline`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: add source helpers and ingestion pipeline"
```

---

## Task 7: RRL parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/rrl.rs`
- Test: `backend/crates/uke-ingestor/tests/rrl.rs`

**Interfaces:**
- `pub async fn discover(ctx) -> Result<Vec<Snapshot>>` delegates to `DaneClient` dataset `1070`.
- `pub fn parse(archive, ctx) -> Result<ParseResult>` reads all XLSX entries.

- [ ] **Step 1: Write failing tests**

Build a ZIP with two XLSX files using `rust_xlsxwriter`/`zip`; headers are the real 24 columns. Rows:
1. `RRL/A/A/0001/2017`, valid_to `2027-01-10`, `Starachowice 1`, `FB`, `A`, `21E03'40"`, `51N02'21"`, `5`, `Starachowice, 1 Maja 12`, `6`, azimuth `None`, elevation `None`, `V`, gain `2`, antenna height `3`, ground `260`, patterns, tx `448.68750, 448.70000`, rx `448.68750, 448.70000`, bandwidth `12.50, 12.50`, rx bandwidth same, operator `SECURITAS POLSKA Sp. z o.o.`.
2. Same permit, name `ML`, kind `ML`, tx `168.58750, 168.67500`, bandwidth `12.50, 12.50`.
3. Missing coordinates row with empty DMS and `R obsł` blank.

Assert:
- 3 source rows, 3 stations (different business keys), 5 channels total.
- Station 1: permit, name, kind FB, location precision EXACT, lat/lon correct, coverage 5, operator, valid_to, status ACTIVE, channel frequencies exact Hz, bandwidth 12_500, erp_dbw 6, erp_watts ≈ 3.981, polarization V.
- Station 2: kind ML, two channels.
- Station 3: location None, precision UNKNOWN, valid_to maybe past → EXPIRED.
- `rejects_unknown_rrl_header`: a ZIP with a header missing `Częstotliwości nadawcze` returns an error naming the file.
- `rrl_missing_coordinates_are_unknown` explicitly asserts null/UNKNOWN.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test rrl`

- [ ] **Step 3: Implement**

Use `read_xlsx_table` on every `*.xlsx` entry. Require headers: `nr referencyjny`, `ważna do`, `nazwa stacji`, `rodz stacji`, `rodz sieci`, `dł geo`, `szer geo`, `r obsł`, `lokalizacja stacji`, `erp`, `azymut`, `elewacja`, `polar`, `zysk ant`, `h anteny`, `h terenu`, `ch-ka poz`, `ch-ka pion`, `częstotliwości nadawcze`, `częstotliwości odbiorcze`, `szer kanałów nad`, `szer kanałów odb`, `operator`, `adres operatora`. Normalize headers (lowercase, collapse whitespace). Unknown/missing required headers → `IngestError::Parse` with file and missing header.

Mapping:
- `nr referencyjny` → `permit_number`/`source_record_id`.
- `ważna do` → `valid_to` (cell date/string).
- `nazwa stacji` → `station_name`.
- `rodz stacji` → `StationKind` via `FromStr`; invalid → issue.
- `rodz sieci` → `network_type`.
- `dł geo`/`szer geo` → `parse_longitude_dms`/`parse_latitude_dms`; both required for a location; if either missing/blank, location None/UNKNOWN.
- `r obsł` → coverage (blank/`-` → None).
- `lokalizacja stacji` → location_name (blank → None).
- `erp` → erp_dbw; `erp_watts = dbw_to_watts`.
- `azymut`, `elewacja`, `zysk ant`, `h anteny` → numeric.
- `polar` → Polarization via `FromStr`.
- `częstotliwości nadawcze` → `parse_frequency_list_hz(text, MHz)`; `częstotliwości odbiorcze` → same.
- `szer kanałów nad`/`odb` → `parse_decimal_list` (kHz) → Hz.
- Channel count = max(tx.len, rx.len, bw.len); for i: tx = tx[i] if present else rx[i] with role RX; rx = rx[i] if tx present; bandwidth = bw_tx[i] or bw_rx[i]; if both tx and rx missing, skip with issue.
- `operator` → operator_name.
- `adres operatora`, `h terenu`, patterns → raw JSON only.
- Station: source_type RRL, kind from source, network_type, location precision, status ACTIVE if valid_to null or >= snapshot else EXPIRED, data_quality HIGH, occurrence_count 1, source provenance, channels role TX/RX, channel status same.
- Raw JSON uses the original headers/values for the row.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test rrl`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse rrl snapshots"
```

---

## Task 8: Radiolink parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/radiolink.rs`
- Test: `backend/crates/uke-ingestor/tests/radiolink.rs`

**Interfaces:**
- `discover` delegates to dataset `1066`.
- `parse` reads `linie_radiowe_stan_na_*.xlsx`.

- [ ] **Step 1: Write failing tests**

XLSX headers: `Dl_geo_Tx`, `Sz_geo_Tx`, `Miejscowość Tx`, `Dl_geo_Rx`, `Sz_geo_Rx`, `Miejscowość Rx`, `f [GHz]`, `Nr_kan`, `Szer_kan [MHz]`, `Polaryzacja`, `EIRP [dBm]`, `H_ant_Tx [m npt]`, `H_ant_Rx [m npt]`, `Operator`, `Nr_pozw/dec`, `Rodz_dec`, `Data_wydania`, `Data_ważn_pozw/dec`.

Rows:
1. A→B, permit `4071.2019.5`, f `22.1165`, bandwidth `3.5`, EIRP `55`, H_ant_Tx `15`, H_ant_Rx `15`, polarization V.
2. B→A, same permit/frequency/bandwidth/EIRP/antenna heights.
3. A→B, same permit, f `23.1245`, bandwidth `3.5`, EIRP `55`.
4. Different permit C→D, f `12.807`.

Assert:
- 2 stations: link group AB (2 frequencies), link group CD (1 frequency).
- AB has 2 channels, each `freq_tx_hz` exact GHz→Hz, bandwidth 3_500_000, `eirp_dbm` 55, `antenna_height_agl` 15, polarization V, `channel_role LINK`.
- AB `business_key` equals BA `business_key`; `station_row_hash` equals; `link_group_key` same.
- AB location/point_b are canonical lower-first; `link_length_km` and `link_bearing_deg` match the canonical pair; channel azimuth equals `link_bearing_deg`.
- `reverse_radiolink_rows_collapse_to_one_station` uses the accumulator and asserts 1 station, 2 sources, 2 channels for the AB group.
- Missing coordinates → issue, row skipped.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test radiolink`

- [ ] **Step 3: Implement**

Read the XLSX table. Required headers as above. For each row:
- Parse Tx/Rx coordinates; if either fails, issue and skip.
- Parse f GHz, bandwidth MHz, EIRP dBm, H_ant_Tx/Rx, polarization, permit, dates.
- Canonicalize `(tx, rx)` with `core_models::keys::canonical_link_endpoints`.
- `link_group_key = core_models::keys::link_group_key(Some(permit), tx, rx)`.
- Group rows by `link_group_key` in a `HashMap<String, LinkGroup>`; each group stores canonical endpoints, canonical city names, permit, dates, and a `Vec<LinkRow>`.
- Choose the canonical row: the row whose Tx endpoint equals the canonical first endpoint (rounded microdegree); if none, the first row. Use its EIRP, H_ant, polarization, valid dates, permit status, operator.
- Build one `StationDraft` per link group:
  - location = canonical first; point_b = canonical second; location_name = city of canonical first; station_name = `"{city_first} - {city_second}"`; station_kind LINK; network_type `PUNKT-PUNKT`; callsign None; status active/expired; location_precision EXACT; data_quality HIGH; coverage None; link_group_key; link_length_km = haversine; link_bearing_deg = initial_bearing; permit, permit_status, valid_from/to; operator_name.
  - Channels: for each distinct `(freq_tx_hz, bandwidth_hz)` in the group, use the canonical row's EIRP/H_ant/polarization; `freq_rx_hz = None`; `azimuth_deg = link_bearing_deg`; `channel_role LINK`; `erp_dbw = None`; `eirp_dbm`; `antenna_height_agl`; `polarization`; status; valid dates.
  - Sources: every row in the group as a `SourceDraft` with `source_record_id = permit`, raw JSON.
- The accumulator will not duplicate because each group is one `ParsedStation`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test radiolink`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse radiolink snapshots"
```

---

## Task 9: PWP parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/pwp.rs`
- Test: `backend/crates/uke-ingestor/tests/pwp.rs`

**Interfaces:**
- `discover` delegates to dataset `940`.
- `parse` reads `Wykaz pozwolen PWP *.xlsx`.

- [ ] **Step 1: Write failing tests**

Headers as observed. Rows:
1. `Gmina Chrzanów`, `DC.WSZ.5101.18037.2021.2`, `Pozwolenie (nowe)`, `13-01-2021`, `13-01-2031`, lon `192405`, lat `500828`, `8.5`, `Chrzanów`, `Henryka 20`, `120303`, `6246.04`, `6246.04`, `L6T7`, `21`, `5`, `45`, `90`, `90`.
2. Same site, f `6253.04`.
3. Same site, f `6260.04`, different azimuth `135`.

Assert:
- 1 station (same permit/operator/coords/coverage), 3 channels.
- Location precision PACKED_DMS; lat/lon exact; TERYT `120303`; coverage 5; `eirp_dbm` 21; `erp_watts` ≈ 0.1259; azimuth 45/45/135; `freq_tx_hz` exact GHz; `freq_rx_hz` same.
- `pwp_packed_dms_precision` explicitly asserts `PACKED_DMS`.
- A row with invalid packed DMS → issue and skip.
- A row with `Data wydania` `13-01-2021` parses (normalize `-` to `.` for day-first dates).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test pwp`

- [ ] **Step 3: Implement**

Read XLSX table. Required headers: `nazwa operatora`, `nr decyzji`, `rodzaj decyzji`, `data wydania`, `data ważności`, `dł geogr stacji`, `szer geogr stacji`, `h_ant [m npt]`, `miejscowość`, `ulica nr`, `kod gus gminy`, `f nad [ghz]`, `f odb [ghz]`, `moc_nad [dbm]`, `promień [km]`, `azymut sektora [°]`, `elewacja anteny [°]`, `szer. głównej wiązki anteny [°]`.

Station identity: group rows by `(permit_number, operator_name, packed lat/lon)`; station coverage = max `promień` across rows; station_name = `"{operator} - {city}"`; location_name = city; location precision PACKED_DMS; station_kind FB; network_type PWP; data_quality MEDIUM; valid_from/to from the canonical row; status active/expired; operator_name; teryt_code; source_record_id = permit. Channels: one per row; freq tx/rx GHz; eirp_dbm; erp_watts = dbm_to_watts; antenna_height_agl; azimuth; elevation; role TX; status; valid dates. Store beamwidth/street/symbol plan in raw.

Dates: `DD-MM-YYYY` → replace `-` with `.` before `parse_date`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test pwp`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse pwp snapshots"
```

---

## Task 10: Broadcast radio parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/broadcast.rs`
- Test: `backend/crates/uke-ingestor/tests/broadcast.rs`

**Interfaces:**
- `discover` delegates to dataset `723`.
- `parse` reads all CSV files in the ZIP.
- Shared helpers for TV in Task 11 live in `broadcast.rs` and are `pub(crate)`.

- [ ] **Step 1: Write failing tests**

Fixtures as raw bytes:
- UTF-8 BOM UKF CSV with headers including `F [MHz]`, `Nazwa stacji`, `Lokalizacja stacji`, `Dł. geogr.`, `Sz. geogr.`, `H ant.`, `Pol.`, `Syst.`, `ERP[dBW]`, `ERP[kW]`, `Char.`, `0°..350°`; one row with 36 direction values, frequency 99.5, ERP 20 dBW/0.1 kW.
- CP1250 DAB CSV with 66 columns, `Czestotliwość środkowa [MHz]` 201.072, `Szerokość kanału [MHz]` 1.536, `Charakterystyka` `ND`, 36 zeros, `System emisji` `T-DAB`.
- CP1250 longwave CSV with `F [kHz]` 225.0, `System emisji` `AM`, `ERP[kW]` 1000, `Char.` `D`, 36 values.
- A file with an unknown header set returns an error naming the file.

Assert:
- UKF row → 1 station, 36 channels with azimuth 0..350, freq 99_500_000, erp_dbw 20, erp_watts 100, polarization V, station kind BROADCAST, location precision EXACT.
- DAB row → 1 station, 1 channel (ND), freq 201_072_000, bandwidth 1_536_000, modulation OFDM, `modulation_source SOURCE`.
- Longwave row → 1 station, 36 channels, freq 225_000, erp_watts 1_000_000, modulation AM.
- `decodes_utf8_bom_and_cp1250` asserts both encodings decode `Łódź` correctly.
- `rejects_unknown_rrl_header`-style: unknown header → error.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test broadcast`

- [ ] **Step 3: Implement**

Use `read_csv_table` for each CSV. Normalize headers. Determine the schema by required headers:
- UKF/mediumwave: `f [mhz]`, `nazwa stacji`, `lokalizacja stacji`, `dł. geogr.`, `sz. geogr.`, `erp[dbw]`, `erp[kw]`, `char.`, direction columns.
- DAB/TV: `czestotliwość środkowa [mhz]` or `częstotliwość środkowa [mhz]`, `szerokość kanału [mhz]`, `nazwa multipleksu`/`nazwa stacji`, `dł.geogr. (wgs84)`, `sz.geogr. (wgs84)`, `erp[dbw]`, `erp[kw]`, `charakterystyka`, direction columns.
- Longwave: `f [khz]`, `m1 dł.geogr. wgs84`, `m1 sz.geogr. wgs84`, `erp[kw]`, `char.`, direction columns.

Station:
- source_type BROADCAST_RADIO; station_kind BROADCAST; network_type `UKF`/`DAB`/`LW`/`MW`; station_name = `Nazwa stacji` or `Nazwa multipleksu`; location_name = `Lokalizacja stacji`; coordinates DMS → EXACT; valid_from/to; status; data_quality HIGH; operator_name = `Nadawca` or `Wnioskodawca`; permit_number; permit_status = `Status`; source_record_id = permit.
- Channels: frequency from MHz/kHz; bandwidth from `Szerokość kanału` if present; erp_dbw/erp_watts; antenna_height_agl; polarization; modulation: `T-DAB`/`DVB-T2`/`DAB` → OFDM, `5G Broadcast` → Digital, `AM` → AM, ITU-like `Syst.` → parse_emission_code and use ITU; otherwise Unknown; `modulation_source` ITU/SOURCE/None.
- Direction pattern: if `Char.` is `ND` or all direction values are zero, one channel with azimuth None; else 36 channels with azimuth 0..350 and the same frequency/ERP. Store the pattern values in raw.
- For longwave, use M1 coordinates; M2 stays raw.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test broadcast`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse broadcast radio snapshots"
```

---

## Task 11: TV parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/tv.rs`
- Test: `backend/crates/uke-ingestor/tests/tv.rs`

**Interfaces:**
- `discover` delegates to dataset `994`.
- `parse` reads `pozwolenia_ntc_h/r*.csv` using the shared broadcast helpers.

- [ ] **Step 1: Write failing tests**

CP1250 TV CSV with headers as observed; rows:
1. `5G Broadcast - eksperyment`, frequency 634 MHz, bandwidth 8 MHz, `System emisji` `5G Broadcast`, 36 direction values, ERP 40 dBW/10 kW.
2. DVB-T2 row, frequency 474 MHz, bandwidth 8 MHz, `Charakterystyka` `D`, 36 values.
3. `ND` row.

Assert:
- 3 stations (different multiplex/station names); 36 channels for directional rows, 1 for ND.
- Frequencies exact Hz; bandwidth 8_000_000; modulation Digital for 5G Broadcast, OFDM for DVB-T2; station kind BROADCAST; source_type BROADCAST_TV; location precision EXACT.
- `rejects_unknown_tv_header` returns an error naming the file.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test tv`

- [ ] **Step 3: Implement**

Reuse the broadcast header/schema detection and channel builder. TV-specific:
- source_type BROADCAST_TV; network_type `DVB-T` or `5G Broadcast` based on `System emisji`.
- station_name = `Nazwa multipleksu` if present else `Nazwa stacji`; location_name = `Lokalizacja stacji`.
- frequency = `Częstotliwość środkowa [MHz]`; bandwidth = `Szerokość kanału [MHz]`.
- `System emisji`: `DVB-T2`/`DVB-T` → OFDM, `5G Broadcast` → Digital; `modulation_source SOURCE`.
- 36 directions when `Charakterystyka` is `D` or any direction value nonzero; otherwise one ND channel.
- ERP dBW/kW; antenna height; polarization.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test tv`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse tv snapshots"
```

---

## Task 12: Amateur parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/amateur.rs`
- Test: `backend/crates/uke-ingestor/tests/amateur.rs`

**Interfaces:**
- `discover` delegates to dataset `1051`.
- `parse` reads the four CP1250 CSV files.

- [ ] **Step 1: Write failing tests**

Fixtures:
- `individuals`: `14/I/C/2016;2026-09-20;SQ4TES;Kategoria1;500;Kleosin`.
- `clubs`: one row with applicant/enduser personal names/addresses and `station_city=STAROGARD GDAŃSKI`, `lat=53.9`, `lng=18.7`; one row with empty lat/lng.
- `individual_devices`: `DC.WML...;2030-12-01;SR9UAL;Kategoria5;15;PrzemiennikFMDV;"";431.05;438.65;Łódź`.
- `club_devices`: one repeater row with callsign and station city.

Assert:
- Individual → SITE station, callsign, location None/UNKNOWN, location_name city, no channels, data_quality LOW, status EXPIRED if valid_to before snapshot.
- Club with coords → SITE, location EXACT, data_quality MEDIUM, no channels.
- Club without coords → UNKNOWN.
- Device → REPEATER station, one channel: tx 438_650_000, rx 431_050_000, role TX, erp_watts 15, location None/UNKNOWN, location_name Łódź, callsign SR9UAL.
- APRS device with output list `"439.875, 144.8"` → two channels.
- `club_personal_fields_are_not_persisted`: the raw JSON and DB fields contain no applicant/enduser name/street/house/number; only callsign/city/technical fields.
- `amateur_city_only_is_unknown`: location null + UNKNOWN.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test amateur`

- [ ] **Step 3: Implement**

Decode each CSV as CP1250 (fallback UTF-8 if valid). Parse headers; required:
- individuals: `number`, `valid_to`, `call_sign`, `category`, `transmitter_power`, `station_location`.
- clubs: the same plus `station_city`, `lat`, `lng`; ignore `applicant_*`, `enduser_*`, `station_street`, `station_house`, and `station_number` entirely.
- devices: `number`, `valid_to`, `call_sign`, `category`, `transmitter_power`, `name_type_station`, `emission`, `input_frequency`, `output_frequency`, `station_location`.
- club_devices: same as devices plus club station fields; ignore names/addresses.

Station:
- source_type AMATEUR; station_kind SITE for individuals/clubs, REPEATER for category 5 devices; station_name = callsign for individuals/clubs, `name_type_station` for devices; callsign; location_name = station_location/station_city; location = clubs lat/lng if present (parse comma/dot) else None; precision EXACT for coords, UNKNOWN otherwise; data_quality LOW/ MEDIUM; status active/expired; valid_to; operator_name None (RODO); permit_number = number; source_record_id = number.
- Channels for devices: parse output/input frequency lists in MHz; for each output index, tx = output, rx = input[index] if present; if no output, tx = input, role RX; emission code parse; bandwidth from ITU; modulation; `erp_watts` = transmitter_power; role TX/RX; status; valid dates.
- Raw JSON: build from only the allowed fields (number, valid_to, call_sign, category, transmitter_power, name_type_station, emission, input_frequency, output_frequency, station_location, station_city, lat, lng). Never include applicant/enduser fields.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test amateur`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse amateur snapshots"
```

---

## Task 13: GSM parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/gsm.rs`
- Test: `backend/crates/uke-ingestor/tests/gsm.rs`

**Interfaces:**
- `discover` delegates to dataset `1075`.
- `parse` reads all 20 XLSX files and returns `ParseResult { data: ParsedData::NetworkSites(Vec<NetworkSiteDraft>), .. }`.

- [ ] **Step 1: Write failing tests**

XLSX fixtures for `5G700` and `GSM-R` with headers as observed. Rows:
- 5G700: Orange, permit, `zmP`, valid_to 2035-12-31, lon `21E04'59"`, lat `52N04'44"`, Konstancin, `Leśna 15/17, 4`, IdStacji `14841`, TERYT `1418023`.
- GSM-R: PKP PLK, permit, valid_to 2035-03-31, lon `16E21'06"`, lat `51N12'54"`, Szczedrzykowice, IdStacji `11033`, TERYT `0209073`.

Assert:
- 5G700 → network site `network_type NR`, band 703-803 MHz, site_ref, TERYT, location EXACT, operator, permit, status ACTIVE.
- GSM-R → `network_type GsmR`, band 876-925 MHz, operator PKP PLK.
- Duplicate site rows in the same file collapse; same IdStacji in different bands remains distinct (different network type).
- `NetworkType::GsmR` round-trips.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test gsm`

- [ ] **Step 3: Implement**

For each XLSX file, derive network type and band from the filename prefix:
- `GSM900`/`GSM1800` → Gsm, bands 880-960 / 1710-1880 MHz.
- `GSM-R` → GsmR, band 876-925 MHz.
- `UMTS900`/`UMTS2100` → Umts, 880-960 / 1920-2170 MHz.
- `LTE420`/`450`/`700`/`800`/`900`/`1800`/`2100`/`2600` → Lte, corresponding bands.
- `5G700`/`900`/`1800`/`2100`/`2600`/`3600` → Nr, corresponding bands.
- `CDMA420` → Cdma, 410-430 MHz.
Unknown prefix → error naming the file.

Required headers: `nazwa operatora`, `nr decyzji`, `rodzaj decyzji`, `data ważności`, `dł geogr stacji`, `szer geogr stacji`, `miejscowość`, `lokalizacja`, `idstacji`, `teryt`.
Build `NetworkSiteDraft`: source_type GSM, network_type, band_min/max, site_ref, location DMS, location_name, teryt, operator_name, permit_number, status, valid_to, source provenance. `business_key`/`row_hash` from core-models. Deduplicate network sites with `core_models::dedup::deduplicate_network_sites`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test gsm`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse gsm network sites"
```

---

## Task 14: Airport PDF parser

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/airport.rs`
- Test: `backend/crates/uke-ingestor/tests/airport.rs`
- Fixture: `tests/fixtures/airport/airport_layout.txt`

**Interfaces:**
- `discover` delegates to `UkeBipClient` and filters `BIP_AIRPORT`.
- `parse` extracts text with `pdf::extract_text` and parses lines.

- [ ] **Step 1: Write failing tests**

Fixture text lines:
```text
3,400 8,33 J3E MIELEC TEST nadawczo-odbiorcza do łączności ze statkami powietrznymi 212744 501920 Mielec EPML DC.WML.5101.3328.2026.6 Pozwolenie 25.06.2036
118,025 25 5K00A3EJN MAZURY TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn-Mazury Port Lotniczy Olsztyn-Mazury DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027
110,300 A8XXF KRW radiodalmierz DME do radionawigacji lotniczej 194705 500440 Balice
Międzynarodowy Port Lotniczy
im. Jana Pawła II Kraków - Balice
DC.WML.5101.1610.2020.6 Pozwolenie 28.07.2030
```

Assert:
- 3 stations; 3 channels.
- Frequencies exact Hz; emission codes parsed; bandwidth from channel width when present; callsigns; packed coordinates (lon 212744 → 21.4622, lat 501920 → 50.3222); valid_to; permit/document; decision type.
- Multi-line address is joined into `location_name`; station name/callsign correct.
- `rejects_malformed_airport_line` returns an issue for a line with no coordinates/document.
- Location precision PACKED_DMS.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test airport`

- [ ] **Step 3: Implement**

- `pdf::extract_text` for the raw PDF; for tests, `parse_text(&str)`.
- Remove repeated headers, page numbers, and blank lines. Accumulate continuation lines until the next line starts with a frequency token.
- Parse from the right: document number `(?:DC|DZC)\.[A-Z0-9.]+`, decision type (`Pozwolenie`, `Decyzja zmieniająca`, `Zezwolenie`), valid_to `\d{1,2}\.\d{1,2}\.\d{4}`.
- Parse from the left: frequency `\d{1,3}(?:,\d+)?`, optional offset, optional bandwidth, emission code `[A-Z0-9]{2,10}`.
- Find the two 6-digit packed DMS tokens after the station type/purpose; first is longitude, second latitude. If not found, issue.
- Middle: callsign/station type/purpose/address; use the known station-type phrases (`nadawczo-odbiorcza`, `radiolatarnia`, `radiodalmierz`, `radiolatarnia DVOR`, `radiodalmierz DME`, `radiolatarnia kierunku ILS`, etc.) to split callsign from type; the address is the remaining text before the document number.
- Build `StationDraft`: source_type AIRPORT, station_kind AIRPORT, station_name = callsign, callsign, location_name = address, permit_number = document, permit_status = decision type, valid_to, status, location precision PACKED_DMS, data_quality HIGH, network_type `LOTNICZA`, source_record_id = document. Channel: frequency MHz, bandwidth kHz, emission_code, modulation/ITU, is_digital, role TX, status, valid dates.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test airport`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse airport pdf snapshots"
```

---

## Task 15: Registry PDF parsers

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/registry.rs`
- Test: `backend/crates/uke-ingestor/tests/registry.rs`
- Fixtures: `tests/fixtures/registry/{ship,coast,aircraft,rlok}.txt`

**Interfaces:**
- `discover` filters `BIP_SHIP`, `BIP_COAST`, `BIP_AIRCRAFT`, `BIP_RLOC`.
- `parse` extracts text, dispatches by `dataset_id`, and returns `ParseResult { data: ParsedData::Registry(Vec<RegistryEntryDraft>), .. }`.

- [ ] **Step 1: Write failing tests**

Ship lines:
```text
3.10.2026 PAS-74 SPG4490
4.10.2026 PATCHANKA SPS3446 261032820
10.10.2026 AGT-01 SR2488 261182488 9261182488
```
Coast:
```text
OGD.WKR.5101.686.2016.2 14.10.2026 BCT - Bałtycki Terminal Kontenerowy Spółka z o.o.
```
Aircraft:
```text
DZC.WML.5101.915.2016.2 29.08.2026 Samolot ultralekki Rotax 912 UL SPYUR Aktualna Pozwolenie
```
Rlok:
```text
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A.
stacja radarowa do detekcji bezzałogowych statków powietrznych
9700-10000 Mhz Warszawa
```

Assert:
- Ship: `MARITIME_SHIP`, name, callsign, MMSI, ATIS, valid_to, status.
- Coast: `MARITIME_COAST`, permit, name, valid_to.
- Aircraft: `AVIATION_AIRCRAFT`, permit, aircraft_type, callsign, status.
- Rlok: `RADIOLOCATION` (or `RADIONAVIGATION` if purpose contains `radionawig`), permit, name, frequency_min/max, location, valid_to.
- `registry_entry_business_key` stable across equivalent whitespace/case; rerun idempotent.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test registry`

- [ ] **Step 3: Implement**

- Ship: line starts with `DD.MM.YYYY`; remaining tokens: name (free text), callsign, MMSI, optional ATIS. Use the last 1–2 numeric tokens as MMSI/ATIS and the first token after the date as the name; the callsign is the token before MMSI. Multi-word ship names are supported by taking the longest prefix that leaves a callsign/MMSI pair.
- Coast: line starts with document, then date, then applicant name; split on whitespace with a regex.
- Aircraft: document, date, aircraft type/kind (free text), callsign, processing status, decision type; use the last three tokens for callsign/status/decision.
- Rlok: accumulate lines until the next date-prefixed line; parse date, permit, user (first line after permit), purpose (middle), frequency (`\d+(?:-\d+)?\s*MHz`), location (last token). Frequency range → min/max Hz; single frequency → both min/max equal.
- Build `RegistryEntryDraft` with source_type REGISTRY, registry_type, source_dataset `BIP_*`, source_file, source_url, source_license `UKE BIP`, valid_to, status. The `registry_entries` schema has no raw JSON column; fields not modeled (for example rlok purpose or aircraft decision type) are intentionally dropped and must not be added to the schema in this plan.
- Deduplicate registry entries by business_key; write with `write_registry`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test registry`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor
git commit -m "feat: parse uke registry pdfs"
```

---

## Task 16: PKP parser and reference seed

**Files:**
- Create: `backend/crates/uke-ingestor/src/sources/pkp.rs`
- Create: `backend/data/reference/pkp_channels.csv`
- Test: `backend/crates/uke-ingestor/tests/pkp.rs`
- Test: `backend/crates/uke-ingestor/tests/reference.rs`

**Interfaces:**
- `discover` filters `PKP_LINES`/`PKP_GSM_R`.
- `parse_lines`, `parse_gsm_r`.
- `seed_reference(&DbWriter, &Path) -> Result<RunCounts>`.

- [ ] **Step 1: Write failing tests**

PKP lines XLSX with six header rows and data:
```text
  1 | WARSZAWA ZACHODNIA - KATOWICE | WARSZAWA ZACHODNIA | 2.405 | KATOWICE | 318.686 | ...
  2 | WARSZAWA ZACHODNIA - TERESPOL | WARSZAWA ZACHODNIA | -2.425 | GRANICA PAŃSTWA | 211.657 | ...
```
GSM-R XLSX with header rows:
```text
IZ WARSZAWA | 9 | Baseline 1 | 16.79 | 70.55 | note
```
Assert:
- Lines parse 2 rows; line_number trimmed; start/end km numeric; notes.
- GSM-R parse 1 segment; region, line, baseline, km; FK resolves after lines.
- Rerun idempotent.
- Reference CSV has R8 150_500_000 MEDIUM and 150_125_000 LOW; seed upserts two rows; rerun no duplicates.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p uke-ingestor --test pkp --test reference`

- [ ] **Step 3: Implement**

- Lines: read the sheet whose name contains `dane` via `read_xlsx_sheet`, find the header row containing `Nr linii` and `Nazwa` (rows 1–5 are metadata), map `Nr linii`, `Nazwa`, `Nazwa początku linii`, `Km początku`, `Nazwa końca linii`, `Km końca`, `Uwagi`. Build `PkpLineRow`; return `ParsedData::PkpLines`.
- GSM-R: read the sheet whose name contains `dane`, find the header row containing `Nr linii` and `Wersja wzorca GSM-R`; map `Zakład Linii Kolejowych`, `Nr linii`, `Wersja wzorca GSM-R`, `Początek obszaru GSM-R`, `Koniec obszaru GSM-R`, `Uwagi`. Return `ParsedData::PkpGsmR`.
- Upsert lines first, then segments.
- Reference CSV columns: `channel_group,channel_name,freq_hz,bandwidth_hz,mode,description,line_ids,source,source_url,license,confidence`. Parse and upsert `reference_channels`; `line_ids` comma-separated → text[]; `confidence` HIGH/MEDIUM/LOW; `reviewed_at = now()`. Tests locate the file with `env!("CARGO_MANIFEST_DIR")/../../data/reference/pkp_channels.csv`.
- Seed file contains exactly the R8 primary/variant rows from the handoff.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p uke-ingestor --test pkp --test reference`

- [ ] **Step 5: Format, lint, commit**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
git add backend/crates/uke-ingestor backend/data/reference/pkp_channels.csv
git commit -m "feat: parse pkp metadata and seed reference channels"
```

---

## Task 17: Orchestration, deployment, CI, docs

**Files:**
- Modify: `backend/crates/uke-ingestor/src/sources/mod.rs`
- Modify: `backend/crates/uke-ingestor/src/pipeline.rs`
- Modify: `backend/crates/uke-ingestor/src/main.rs`
- Create: `backend/Dockerfile.ingestor`
- Modify: `deploy/coolify.md`
- Modify: `README.md`
- Modify: `.github/workflows/ci.yml`
- Modify: `Makefile`
- Create: `scripts/ingest-smoke.sh`

**Interfaces:**
- `Source::discover`/`parse` dispatch for all sources.
- `run --all` order: RRL, radiolink, PWP, radio, TV, amateur, GSM, airport, registry, PKP; after PKP, seed the bundled reference CSV. `run --source ...` never seeds reference.
- CLI `sources` prints dataset IDs and formats.
- `seed-reference` implemented for manual re-seeding.

- [ ] **Step 1: Write failing tests/checks**

- `tests/pipeline.rs`: `run_all` with fake source adapters reports each source and continues after a failure; `--fail-fast` stops.
- `scripts/ingest-smoke.sh` check: shellcheck clean; `make -n ingest` shows the command.
- CI YAML parse and no-deploy grep.
- Dockerfile static checks: builder/runtime digests, `poppler-utils`, `uke-ingestor`, non-root user? The foundation API runs as root; the ingestor can create a `rf` user. The plan can specify a non-root user for the ingestor (good practice). The Dockerfile creates `useradd --system --uid 10001 rf` and `USER rf`; the app writes temp files under `/tmp`; okay. The DB/S3 env no files. Good.

- [ ] **Step 2: Implement**

- Orchestration dispatch.
- Dockerfile.ingestor:
  ```dockerfile
  FROM rust:1.99.1-trixie@sha256:931c2c0531a8b143e044f0f3914dfe802f15bb3d1955f0b657e9359327ac2ffc AS builder
  RUN apt-get update && apt-get install -y --no-install-recommends cmake clang \
      && rm -rf /var/lib/apt/lists/*
  WORKDIR /app
  COPY Cargo.toml Cargo.lock ./
  COPY crates ./crates
  RUN cargo build --release -p uke-ingestor --locked

  FROM debian:trixie-slim@sha256:62bd423aeee912639ca8ee681c2b762cb3e25137e0a92b20be455898a9f034ad
  RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates poppler-utils \
      && rm -rf /var/lib/apt/lists/* \
      && useradd --system --uid 10001 --create-home rf
  WORKDIR /app
  COPY --from=builder /app/target/release/uke-ingestor /app/uke-ingestor
  COPY data/reference /app/data/reference
  USER rf
  ENTRYPOINT ["/app/uke-ingestor"]
  ```
- Coolify docs: add a "Scheduled ingestion" section:
  - New resource from repo, Dockerfile `backend/Dockerfile.ingestor`, no public port.
  - Env: `DATABASE_URL` = `rf_app` URL, `S3_*`, `RUST_LOG=info`, `INGEST_USER_AGENT`.
  - Scheduled task command `/app/uke-ingestor run --all`, monthly; manual deploy only.
  - First-time `seed-reference --file /app/data/reference/pkp_channels.csv`.
  - Logs and failure handling; no auto-deploy.
- README: add "Data ingestion" with source table, commands, cutoff, RODO, licenses, poppler dependency, fixture mode, dry-run, scheduling.
- CI: add `ingestor-db` job or extend `migrations`:
  ```yaml
  - name: Ingestor DB tests
    run: cargo test -p uke-ingestor -- --ignored
    env:
      DATABASE_URL: postgres://rf:rf_dev_password@localhost:5432/rf_platform
  ```
  The job already installs sqlx-cli and runs migrations. Ensure `cargo test -p uke-ingestor` unit tests run in the `test` job (workspace).
- Makefile targets:
  ```make
  ingest:
      cd backend && cargo run -p uke-ingestor -- run --all
  ingest-dry:
      cd backend && cargo run -p uke-ingestor -- run --all --dry-run
  ingest-test:
      cd backend && cargo test -p uke-ingestor
  ingest-test-db:
      cd backend && cargo test -p uke-ingestor -- --ignored
  ingest-smoke:
      ./scripts/ingest-smoke.sh
  ```
- `scripts/ingest-smoke.sh`: source `.env`; create a temp database `rf_platform_ingest_test` via the PostGIS container; run migrations; run `uke-ingestor run --all --fixture-dir tests/fixtures` (requires `tests/fixtures/manifest.json`); assert `stations > 0`, `ingest_runs` succeeded, and no amateur personal fields; drop the test DB. Use `set -euo pipefail`; no destructive operations on `rf_platform`.

- [ ] **Step 3: Run checks**

```bash
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
cargo test -p uke-ingestor
bash -n scripts/ingest-smoke.sh
python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"
grep -q 'poppler-utils' backend/Dockerfile.ingestor
```

- [ ] **Step 4: Commit**

```bash
git add backend/Dockerfile.ingestor backend/crates/uke-ingestor deploy/coolify.md README.md .github/workflows/ci.yml Makefile scripts/ingest-smoke.sh
git commit -m "feat: wire ingestor orchestration and deployment"
```

---

## Task 18: Acceptance, fixture coverage, final docs

**Files:**
- Test: `backend/crates/uke-ingestor/tests/acceptance.rs`
- Test: `backend/crates/uke-ingestor/tests/fixtures.rs`
- Modify: `README.md` if needed
- Modify: `deploy/coolify.md` if needed

**Interfaces:**
- A fixture archive set under `tests/fixtures/` covering every source, with `manifest.json` for CLI fixture runs.
- `acceptance.rs` runs the full pipeline with `--fixture-dir` against a test DB, then asserts counts, idempotency, expiration, history, and RODO.

- [ ] **Step 1: Write the acceptance test (`#[ignore]`)**

Using `#[sqlx::test(migrations = "../../migrations")]`:
- Build snapshots for each source from fixture files (RRL ZIP, radiolink XLSX, PWP XLSX, radio ZIP, TV ZIP, amateur ZIP, GSM ZIP, airport text, registry text, PKP XLSX, reference CSV).
- Run `pipeline::run_snapshots` with the test pool and fixture dir, then call `seed_reference` with the bundled CSV.
- Assert:
  - `stations` count > 0, `station_channels` count > 0, `station_sources` count > 0.
  - `ingest_runs` rows all SUCCEEDED.
  - Force-rerun same snapshots → no new stations/channels/sources; history not duplicated.
  - Run with a removed RRL station → EXPIRED; re-add → REACTIVATED.
  - Radiolink AB/BA → one station, two sources, two channels.
  - Amateur raw JSON contains no `applicant_`/`enduser_`/personal names.
  - City-only amateur rows have `location IS NULL` and `location_precision='UNKNOWN'`.
  - PWP/airport rows have `PACKED_DMS`.
  - GSM network_sites include `GSM-R`.
  - PKP lines/segments exist and FK holds.
  - Reference R8 rows exist with MEDIUM/LOW.

- [ ] **Step 2: Run the acceptance test**

Run: `DATABASE_URL=... cargo test -p uke-ingestor --test acceptance -- --ignored`

Expected: pass.

- [ ] **Step 3: Run the full local verification**

```bash
cargo test --workspace
cargo fmt --all --check
cargo clippy -p uke-ingestor --all-targets -- -D warnings
make ingest-smoke
```

Expected: all green; `ingest-smoke` prints `ingest smoke ok`.

- [ ] **Step 4: Manual network dry-run (documented, not CI)**

```bash
cd backend
cargo run -p uke-ingestor -- run --source rrl --snapshot 2026-09-30 --dry-run
cargo run -p uke-ingestor -- run --source radiolink --snapshot 2026-09-30 --dry-run
cargo run -p uke-ingestor -- run --source gsm --snapshot 2026-09-30 --dry-run
```

Expected: downloads/archives (or dry-run parse), prints positive row counts; the acceptance DB test verifies channel counts. No DB writes in dry-run. Record the counts in the report; do not commit generated data.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/uke-ingestor
git commit -m "test: add ingestor acceptance coverage"
```

---

## Execution Handoff

This plan produces a complete Step 3 ingestor: all UKE dane.gov.pl datasets, UKE BIP airport/registry PDFs, and PLK metadata are discoverable, archived, parsed, diffed, and written to the foundation schema with history and expiration. It also adds the deployment image, Coolify scheduled-task instructions, CI DB tests, and a local smoke script.

After this plan, the next plans are:

1. `api-server + rf-engine` — MVT, scanner, history, LOS, CHIRP.
2. `frontend` — Vite 8 + React 19 + MapLibre 6 + OpenFreeMap `dark`, drawer, time-travel, export, admin.
3. `live-workers + watchdog` — BrandMeister, FM Poland, SondeHub, WebSDR, alerts.

Do not start Step 4 until `cargo test --workspace` is green, the ingestor acceptance test passes against local PostGIS, and a dry-run of RRL/radiolink/GSM produces positive counts.
