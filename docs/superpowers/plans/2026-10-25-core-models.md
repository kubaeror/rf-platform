# core-models Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the pure-Rust `core-models` library: field parsers for Polish RF source data, normalized draft models, canonical keys/hashes, and dedup helpers.

**Architecture:** A dependency-light library crate with focused modules for domain enums, text normalization, DMS/packed-DMS coordinates, PUWG-92 projection, frequency and power units, dates, ITU emission codes, draft models, keys, and dedup. Every parser is total over its documented input domain and returns typed errors for malformed input; non-standard ITU codes degrade to `Unknown` instead of guessing.

**Tech Stack:** Rust 1.99.1 (edition 2024), thiserror 2.0.21, serde 1.0.229, serde_json 1.0.154, sha2 0.11.1, hex 0.4.3, proj4rs 0.2.1, regex 1.13.1, chrono 0.4.45.

**Spec:** `docs/superpowers/plans/2026-10-25-step2-core-models-handoff.md`

## Global Constraints

- Pure library: no database, no network, no filesystem ingestion, no async runtime, no `unsafe`.
- Rust 1.99.1, edition 2024, `rust-version = "1.99"` inherited from the workspace.
- Frequencies are exact Hz as `i64`; never store or key on floating-point frequency values.
- Coordinates are WGS84 EPSG:4326 decimal degrees. `Coordinate::new` rejects non-finite and out-of-range values.
- `location` may be null only when `location_precision = 'UNKNOWN'`; the draft validator enforces this.
- Data cutoff: 2026-01-01. The cutoff is exposed for ingestion filtering; parsers still parse older validity dates.
- Out of scope: APRS, Signal Wiki, Uniden, device registry (dataset 53), paid AIP, OpenRailwayMap public tiles.
- RODO: no personal names or addresses in fixtures; callsigns, cities, and technical parameters only.
- Exact dependency pins for this plan: `thiserror = "2.0.21"`, `serde = { version = "1.0.229", features = ["derive"] }`, `serde_json = "1.0.154"`, `sha2 = "0.11.1"`, `hex = "0.4.3"`, `proj4rs = { version = "0.2.1", default-features = false }`, `regex = "1.13.1"`, `chrono = { version = "0.4.45", default-features = false, features = ["std", "serde"] }`.
- Every task runs `cargo fmt --all --check` and `cargo clippy -p core-models --all-targets -- -D warnings` before commit.
- Do not modify other crates. Do not add dependencies after Task 1. Commit `backend/Cargo.lock` whenever it changes.

## Review Focus

These are the failure modes most likely to bite a person using this library. Each line is pinned to a test in the owning task.

1. **Ambiguous comma lists:** `"145,500,145,600"` and mixed decimal styles such as `"145,500,145.600"` must not silently parse as one frequency or the wrong split. Pinned in Task 4 (`rejects_bare_comma_ambiguity`, `rejects_mixed_decimal_ambiguity`, `parses_dot_decimal_bare_comma_list`, `parses_mixed_decimal_styles_with_comma_space`).
2. **DMS boundaries and axis mismatch:** minutes/seconds at 60, latitude > 90, and an E/W hemisphere in a latitude column must error, not normalize. Pinned in Task 2 (`rejects_minutes_or_seconds_at_sixty`, `rejects_wrong_hemisphere_for_axis`, `rejects_out_of_range_latitude`).
3. **Non-standard ITU codes:** `V1DBN`, `M7WAN`, and truncated codes must not panic or invent a bandwidth/modulation. Pinned in Task 6 (`non_standard_codes_degrade_to_unknown`, `parses_all_real_airport_codes_without_panicking`).
4. **Excel fake leap day and cutoff:** serial `60` is not a real date; the 2026-01-01 cutoff must be explicit. Pinned in Task 5 (`rejects_invalid_dates_and_fake_excel_leap_day`, `cutoff_is_2026_01_01`).
5. **Link/row stability:** reversed radiolink endpoints must share `link_group_key`, and reordered channels must not change `station_row_hash`. Pinned in Task 9 (`link_group_key_is_order_independent`, `station_row_hash_ignores_channel_order_and_provenance`).

---

## File Structure

```text
backend/crates/core-models/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   ├── error.rs
│   ├── enums.rs
│   ├── text.rs
│   ├── coords.rs
│   ├── puwg92.rs
│   ├── frequency.rs
│   ├── units.rs
│   ├── dates.rs
│   ├── itu.rs
│   ├── keys.rs
│   ├── dedup.rs
│   └── models/
│       ├── mod.rs
│       ├── station.rs
│       ├── source.rs
│       └── network_site.rs
└── tests/
    ├── enums.rs
    ├── text.rs
    ├── coords.rs
    ├── puwg92.rs
    ├── frequency.rs
    ├── units.rs
    ├── dates.rs
    ├── itu.rs
    ├── station_models.rs
    ├── source_models.rs
    ├── keys.rs
    ├── dedup.rs
    └── fixtures.rs
```

Each module owns one concern. `models/` holds drafts only; keys and dedup are separate so model validation never depends on hashing.

---

### Task 1: Crate dependencies, errors, domain enums, text normalization

**Files:**
- Modify: `backend/crates/core-models/Cargo.toml`
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/error.rs`
- Create: `backend/crates/core-models/src/enums.rs`
- Create: `backend/crates/core-models/src/text.rs`
- Test: `backend/crates/core-models/tests/enums.rs`
- Test: `backend/crates/core-models/tests/text.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `ParseError`, `ValidationError`; `SourceType`, `StationKind`, `Modulation`, `LocationPrecision`, `DataQuality`, `ChannelRole`, `ModulationSource`, `Polarization`, `StationStatus`, `NetworkType`; `normalize_text`, `normalize_callsign`, `normalize_channel_number`, `normalize_optional_text`, `normalize_optional_callsign`.

- [ ] **Step 1: Write the failing enum and text tests**

`tests/enums.rs`:

```rust
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, NetworkType,
    Polarization, SourceType, StationKind, StationStatus,
};

#[test]
fn enum_strings_match_database_values() {
    assert_eq!(SourceType::Rrl.as_str(), "RRL");
    assert_eq!(SourceType::BroadcastTv.as_str(), "BROADCAST_TV");
    assert_eq!(SourceType::Community.as_str(), "COMMUNITY");
    assert_eq!(StationKind::Fb.as_str(), "FB");
    assert_eq!(StationKind::Broadcast.as_str(), "BROADCAST");
    assert_eq!(Modulation::Ssb.as_str(), "SSB");
    assert_eq!(Modulation::Ofdm.as_str(), "OFDM");
    assert_eq!(LocationPrecision::PackedDms.as_str(), "PACKED_DMS");
    assert_eq!(DataQuality::High.as_str(), "HIGH");
    assert_eq!(ChannelRole::Broadcast.as_str(), "BROADCAST");
    assert_eq!(ModulationSource::Itu.as_str(), "ITU");
    assert_eq!(Polarization::RightCircular.as_str(), "R");
    assert_eq!(StationStatus::ConfirmedDead.as_str(), "CONFIRMED_DEAD");
    assert_eq!(NetworkType::Nr.as_str(), "NR");
}

#[test]
fn station_kind_covers_all_database_values_in_order() {
    let values: Vec<&str> = StationKind::ALL.iter().map(|v| v.as_str()).collect();
    assert_eq!(
        values,
        vec!["FB", "FS", "ML", "MO", "FC", "MS", "FW", "LINK", "SITE", "AIRPORT", "REPEATER", "BROADCAST"]
    );
}

#[test]
fn enums_round_trip_through_serde_json() {
    for value in StationKind::ALL {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(json, format!("\"{}\"", value.as_str()));
        let back: StationKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, *value);
    }
}

#[test]
fn from_str_is_case_insensitive_and_reports_unknown_values() {
    assert_eq!("fb".parse::<StationKind>().unwrap(), StationKind::Fb);
    assert_eq!("broadcast_radio".parse::<SourceType>().unwrap(), SourceType::BroadcastRadio);
    let err = "NOPE".parse::<StationKind>().unwrap_err();
    assert!(err.to_string().contains("StationKind"));
}
```

`tests/text.rs`:

```rust
use core_models::text::{
    normalize_callsign, normalize_channel_number, normalize_optional_callsign,
    normalize_optional_text, normalize_text,
};

#[test]
fn normalize_text_collapses_whitespace_and_case() {
    assert_eq!(normalize_text("  Radio   Łódź\u{00a0}FM "), "radio łódź fm");
}

#[test]
fn normalize_callsign_uppercases() {
    assert_eq!(normalize_callsign(" sp5abc "), "SP5ABC");
}

#[test]
fn normalize_channel_number_strips_trailing_apostrophes() {
    assert_eq!(normalize_channel_number(" 12' "), "12");
    assert_eq!(normalize_channel_number("7A ''"), "7A");
    assert_eq!(normalize_channel_number("  "), "");
}

#[test]
fn optional_normalizers_treat_blank_as_none() {
    assert_eq!(normalize_optional_text(Some("  A  B ")), Some("a b".to_string()));
    assert_eq!(normalize_optional_text(Some("   ")), None);
    assert_eq!(normalize_optional_text(None), None);
    assert_eq!(normalize_optional_callsign(Some(" sp5abc ")), Some("SP5ABC".to_string()));
    assert_eq!(normalize_optional_callsign(Some("  ")), None);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test enums --test text`

Expected: compile error because `core_models::enums` and `core_models::text` do not exist.

- [ ] **Step 3: Add dependencies and implement errors, enums, and text**

`Cargo.toml` dependency block:

```toml
[dependencies]
chrono = { version = "0.4.45", default-features = false, features = ["std", "serde"] }
hex = "0.4.3"
proj4rs = { version = "0.2.1", default-features = false }
regex = "1.13.1"
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
sha2 = "0.11.1"
thiserror = "2.0.21"
```

`src/lib.rs`:

```rust
//! Core domain models, parsers, keys, and dedup helpers for the RF platform.
//!
//! This crate is pure: it performs no I/O and has no database or network
//! dependencies.

pub mod enums;
pub mod error;
pub mod text;
```

`src/error.rs` must define:

```rust
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("empty input")]
    Empty,
    #[error("unknown {enum_name} value: {value}")]
    UnknownEnumValue { enum_name: &'static str, value: String },
    #[error("invalid coordinate: {0}")]
    InvalidCoordinate(String),
    #[error("invalid frequency: {0}")]
    InvalidFrequency(String),
    #[error("ambiguous frequency list: {0}")]
    AmbiguousFrequencyList(String),
    #[error("invalid date: {0}")]
    InvalidDate(String),
    #[error("invalid packed DMS: {0}")]
    InvalidPackedDms(String),
    #[error("invalid emission code: {0}")]
    InvalidEmissionCode(String),
    #[error("invalid PUWG-92 point: {0}")]
    InvalidPuwg92(String),
    #[error("projection error: {0}")]
    Projection(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("location is null but location_precision is {0}")]
    MissingLocationPrecision(crate::enums::LocationPrecision),
    #[error("valid_to is before valid_from")]
    InvalidValidityWindow,
    #[error("point_b_location requires link_group_key")]
    MissingLinkGroupKey,
    #[error("occurrence_count must be positive")]
    InvalidOccurrenceCount,
    #[error("freq_tx_hz must be positive")]
    InvalidTxFrequency,
    #[error("freq_rx_hz must be positive")]
    InvalidRxFrequency,
    #[error("bandwidth_hz must be positive")]
    InvalidBandwidth,
    #[error("band_min_hz must be <= band_max_hz")]
    InvalidBandRange,
}
```

`src/enums.rs` must define a private `string_enum!` macro and use it for these exact variants/values:

| Enum | Variants → values |
| --- | --- |
| `SourceType` | `Rrl→RRL`, `Radiolink→RADIOLINK`, `BroadcastRadio→BROADCAST_RADIO`, `BroadcastTv→BROADCAST_TV`, `Amateur→AMATEUR`, `Airport→AIRPORT`, `Pwp→PWP`, `Gsm→GSM`, `Pkp→PKP`, `Registry→REGISTRY`, `Community→COMMUNITY`, `Manual→MANUAL` |
| `StationKind` | `Fb→FB`, `Fs→FS`, `Ml→ML`, `Mo→MO`, `Fc→FC`, `Ms→MS`, `Fw→FW`, `Link→LINK`, `Site→SITE`, `Airport→AIRPORT`, `Repeater→REPEATER`, `Broadcast→BROADCAST` |
| `Modulation` | `Am→AM`, `Fm→FM`, `Ssb→SSB`, `Cw→CW`, `Pm→PM`, `Pulse→PULSE`, `Ofdm→OFDM`, `Digital→DIGITAL`, `Unknown→UNKNOWN` |
| `LocationPrecision` | `Exact→EXACT`, `PackedDms→PACKED_DMS`, `City→CITY`, `Unknown→UNKNOWN` |
| `DataQuality` | `High→HIGH`, `Medium→MEDIUM`, `Low→LOW`, `Unknown→UNKNOWN` |
| `ChannelRole` | `Tx→TX`, `Rx→RX`, `Link→LINK`, `Broadcast→BROADCAST` |
| `ModulationSource` | `Source→SOURCE`, `Itu→ITU`, `Inferred→INFERRED`, `None→NONE` |
| `Polarization` | `Horizontal→H`, `Vertical→V`, `Mixed→M`, `RightCircular→R`, `LeftCircular→L` |
| `StationStatus` | `Active→ACTIVE`, `Expired→EXPIRED`, `ConfirmedDead→CONFIRMED_DEAD` |
| `NetworkType` | `Gsm→GSM`, `Umts→UMTS`, `Lte→LTE`, `Nr→NR`, `Cdma→CDMA`, `Unknown→UNKNOWN` |

The macro must derive `Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize`, add `#[serde(rename = "<value>")]` to each variant, expose `pub const ALL: &'static [Self]`, and implement `pub const fn as_str(&self) -> &'static str`, `Display`, and `FromStr` (uppercase the trimmed input before matching; unknown values return `ParseError::UnknownEnumValue`).

`src/text.rs` must implement the five functions tested above. `normalize_text` uses `split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()`; `normalize_callsign` uses the same collapse with `to_ascii_uppercase()`; `normalize_channel_number` trims, strips trailing `'`/`"`, trims again, and collapses internal whitespace; the optional variants return `None` for `None` or blank results.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test enums --test text`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/Cargo.lock backend/crates/core-models
git commit -m "feat: add core models vocabulary and text normalization"
```

---

### Task 2: Coordinate type, DMS parsing, packed DMS

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/coords.rs`
- Test: `backend/crates/core-models/tests/coords.rs`

**Interfaces:**
- Consumes: `ParseError`.
- Produces: `Coordinate` with `new(lat: f64, lon: f64) -> Result<Self, ParseError>`, `lat(&self) -> f64`, `lon(&self) -> f64`; `parse_latitude_dms(&str) -> Result<f64, ParseError>`; `parse_longitude_dms(&str) -> Result<f64, ParseError>`; `parse_coordinate_dms(lat: &str, lon: &str) -> Result<Coordinate, ParseError>`; `parse_packed_dms_value(&str) -> Result<f64, ParseError>`; `parse_packed_coordinate(lat: &str, lon: &str) -> Result<Coordinate, ParseError>`.

- [ ] **Step 1: Write the failing coordinate tests**

`tests/coords.rs`:

```rust
use core_models::coords::{
    parse_coordinate_dms, parse_latitude_dms, parse_longitude_dms, parse_packed_coordinate,
    parse_packed_dms_value, Coordinate,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn parses_rrl_dms() {
    let c = parse_coordinate_dms("51N02'21\"", "21E03'40\"").unwrap();
    assert!(close(c.lat(), 51.0 + 2.0 / 60.0 + 21.0 / 3600.0));
    assert!(close(c.lon(), 21.0 + 3.0 / 60.0 + 40.0 / 3600.0));
}

#[test]
fn parses_radiolink_decimal_seconds_with_double_apostrophe() {
    let c = parse_coordinate_dms("54N20'45.3''", "18E43'49.2''").unwrap();
    assert!(close(c.lat(), 54.0 + 20.0 / 60.0 + 45.3 / 3600.0));
    assert!(close(c.lon(), 18.0 + 43.0 / 60.0 + 49.2 / 3600.0));
}

#[test]
fn parses_hemisphere_after_seconds_and_degree_symbol() {
    let c = parse_coordinate_dms("49°51'00\"N", "19°19'41\"E").unwrap();
    assert!(close(c.lat(), 49.0 + 51.0 / 60.0));
    assert!(close(c.lon(), 19.0 + 19.0 / 60.0 + 41.0 / 3600.0));
}

#[test]
fn parses_southern_and_western_hemispheres() {
    assert!(parse_latitude_dms("33S30'00\"").unwrap() < 0.0);
    assert!(parse_longitude_dms("70W15'00\"").unwrap() < 0.0);
}

#[test]
fn rejects_minutes_or_seconds_at_sixty() {
    assert!(parse_latitude_dms("51N60'00\"").is_err());
    assert!(parse_latitude_dms("51N02'60\"").is_err());
}

#[test]
fn rejects_wrong_hemisphere_for_axis() {
    assert!(parse_latitude_dms("51E02'21\"").is_err());
    assert!(parse_longitude_dms("21N03'40\"").is_err());
}

#[test]
fn rejects_out_of_range_latitude_and_longitude() {
    assert!(parse_latitude_dms("91N00'00\"").is_err());
    assert!(parse_longitude_dms("181E00'00\"").is_err());
    assert!(parse_latitude_dms("90N00'01\"").is_err());
}

#[test]
fn parses_airport_and_pwp_packed_dms() {
    let airport = parse_packed_coordinate("501920", "212744").unwrap();
    assert!(close(airport.lat(), 50.0 + 19.0 / 60.0 + 20.0 / 3600.0));
    assert!(close(airport.lon(), 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));

    let pwp = parse_packed_coordinate("500828", "192405").unwrap();
    assert!(close(pwp.lat(), 50.0 + 8.0 / 60.0 + 28.0 / 3600.0));
    assert!(close(pwp.lon(), 19.0 + 24.0 / 60.0 + 5.0 / 3600.0));
}

#[test]
fn parses_seven_digit_packed_values() {
    assert!(close(parse_packed_dms_value("0212744").unwrap(), 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));
    let c = parse_packed_coordinate("0501920", "0212744").unwrap();
    assert!(close(c.lat(), 50.0 + 19.0 / 60.0 + 20.0 / 3600.0));
}

#[test]
fn rejects_invalid_packed_dms() {
    assert!(parse_packed_coordinate("501960", "212744").is_err());
    assert!(parse_packed_coordinate("50192", "212744").is_err());
    assert!(parse_packed_coordinate("911920", "212744").is_err());
    assert!(parse_packed_coordinate("501920", "212760").is_err());
}

#[test]
fn coordinate_new_rejects_non_finite_and_out_of_range() {
    assert!(Coordinate::new(f64::NAN, 0.0).is_err());
    assert!(Coordinate::new(0.0, f64::INFINITY).is_err());
    assert!(Coordinate::new(91.0, 0.0).is_err());
    assert!(Coordinate::new(0.0, 181.0).is_err());
}

#[test]
fn coordinate_deserialization_rejects_invalid_values() {
    assert!(serde_json::from_str::<Coordinate>(r#"{"lat": 91.0, "lon": 0.0}"#).is_err());
    assert!(serde_json::from_str::<Coordinate>(r#"{"lat": 52.0, "lon": 21.0}"#).is_ok());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test coords`

Expected: compile error because `core_models::coords` does not exist.

- [ ] **Step 3: Implement `Coordinate` and the parsers**

Add `pub mod coords;` to `src/lib.rs`.

`Coordinate` has private `lat`/`lon` fields, derives `Debug, Clone, Copy, PartialEq, serde::Serialize`, and validates finite values and ranges in `new`. Implement `serde::Deserialize` manually through a private `CoordinateRepr { lat: f64, lon: f64 }` and `Coordinate::new`, so JSON cannot bypass range validation.

DMS parsing:

- Uppercase the trimmed input with `to_ascii_uppercase()`.
- Try two named-capture regexes, in this order:
  1. hemisphere after degrees: `^\s*(?P<deg>\d{1,3})\s*(?P<hemi>[NSEW])\s*(?P<min>\d{1,2})\s*['′]\s*(?P<sec>\d{1,2}(?:[.,]\d+)?)\s*(?:''|["″])?\s*$`
  2. hemisphere after seconds: `^\s*(?P<deg>\d{1,3})\s*[°º]?\s*(?P<min>\d{1,2})\s*['′]\s*(?P<sec>\d{1,2}(?:[.,]\d+)?)\s*(?:''|["″])?\s*(?P<hemi>[NSEW])\s*$`
- Latitude accepts only `N`/`S`; longitude accepts only `E`/`W`. A wrong hemisphere is an `InvalidCoordinate` error.
- Validate `minutes < 60`, `seconds < 60` (seconds may be decimal with comma or dot), latitude `degrees <= 90`, longitude `degrees <= 180`, and at the exact maximum only `0'0"` is allowed.
- Return signed degrees: `S`/`W` negative.

Packed DMS:

- Trim; accept only ASCII digits with length 6 (`DDMMSS`) or 7 (`DDDMMSS`).
- Split degrees/minutes/seconds, validate minutes/seconds `< 60`, return unsigned decimal degrees.
- `parse_packed_coordinate` treats the values as N/E, checks latitude `<= 90` and longitude `<= 180`, and calls `Coordinate::new`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test coords`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add DMS and packed DMS coordinate parsing"
```

---

### Task 3: PUWG-92 parsing and WGS84 projection

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/puwg92.rs`
- Test: `backend/crates/core-models/tests/puwg92.rs`

**Interfaces:**
- Consumes: `Coordinate`, `ParseError`, `proj4rs`.
- Produces: `Puwg92Point { x_northing: f64, y_easting: f64, height_m: Option<f64> }`; `parse_puwg92_text(&str) -> Result<Puwg92Point, ParseError>`; `puwg92_to_wgs84(Puwg92Point) -> Result<Coordinate, ParseError>`; `wgs84_to_puwg92(Coordinate) -> Result<Puwg92Point, ParseError>`.

- [ ] **Step 1: Write the failing PUWG-92 tests**

`tests/puwg92.rs`:

```rust
use core_models::coords::Coordinate;
use core_models::puwg92::{
    parse_puwg92_text, puwg92_to_wgs84, wgs84_to_puwg92, Puwg92Point,
};

#[test]
fn parses_nmt_style_text() {
    let p = parse_puwg92_text("x=486617&y=637928&h=110.7").unwrap();
    assert_eq!(
        p,
        Puwg92Point { x_northing: 486617.0, y_easting: 637928.0, height_m: Some(110.7) }
    );
    let no_height = parse_puwg92_text("x=486617; y=637928").unwrap();
    assert_eq!(no_height.height_m, None);
}

#[test]
fn converts_known_point_to_wgs84() {
    let c = puwg92_to_wgs84(Puwg92Point {
        x_northing: 486617.0,
        y_easting: 637928.0,
        height_m: None,
    })
    .unwrap();
    assert!((c.lat() - 52.22830333024).abs() < 1e-6);
    assert!((c.lon() - 21.020131525773).abs() < 1e-6);
}

#[test]
fn round_trips_wgs84_to_puwg92() {
    let c = Coordinate::new(52.22830333024, 21.020131525773).unwrap();
    let p = wgs84_to_puwg92(c).unwrap();
    assert!((p.x_northing - 486617.0).abs() < 0.01);
    assert!((p.y_easting - 637928.0).abs() < 0.01);
    assert_eq!(p.height_m, None);
}

#[test]
fn rejects_malformed_puwg92_text() {
    assert!(parse_puwg92_text("x=486617").is_err());
    assert!(parse_puwg92_text("x=abc&y=637928").is_err());
    assert!(parse_puwg92_text("x=NaN&y=637928").is_err());
    assert!(parse_puwg92_text("").is_err());
}

#[test]
fn rejects_non_finite_projection_output() {
    assert!(puwg92_to_wgs84(Puwg92Point {
        x_northing: f64::MAX,
        y_easting: f64::MAX,
        height_m: None,
    })
    .is_err());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test puwg92`

Expected: compile error because `core_models::puwg92` does not exist.

- [ ] **Step 3: Implement PUWG-92 support**

Add `pub mod puwg92;` to `src/lib.rs`.

Use two `std::sync::LazyLock<proj4rs::Proj>` values:

```text
PUWG92: +proj=tmerc +lat_0=0 +lon_0=19 +k=0.9993 +x_0=500000 +y_0=-5300000 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs
WGS84:  +proj=longlat +ellps=WGS84 +towgs84=0,0,0,0,0,0,0 +no_defs
```

Use `proj4rs::adaptors::transform_vertex_2d`. **`proj4rs` longlat coordinates are radians**: convert WGS84 degrees to radians before the inverse transform and convert the forward output radians back to degrees.

- `parse_puwg92_text` splits on `&` or `;`, splits each part on the first `=`, trims, lowercases the key, and accepts `x`/`northing`/`n`, `y`/`easting`/`e`, and `h`/`z`/`height`. Unknown keys are ignored. `x` and `y` are required; values must parse as finite `f64`.
- `puwg92_to_wgs84` maps source `(x_northing, y_easting)` to proj4rs `(easting, northing)`, converts radians to degrees, and returns `Coordinate::new`; projection errors and non-finite/out-of-range results become `ParseError::Projection` or `ParseError::InvalidPuwg92`.
- `wgs84_to_puwg92` converts `Coordinate` degrees to radians, transforms to `(easting, northing)`, checks finiteness, and returns `x_northing = northing`, `y_easting = easting`, `height_m = None`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test puwg92`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add PUWG-92 parsing and projection"
```

---

### Task 4: Frequency parsing and power unit conversions

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/frequency.rs`
- Create: `backend/crates/core-models/src/units.rs`
- Test: `backend/crates/core-models/tests/frequency.rs`
- Test: `backend/crates/core-models/tests/units.rs`

**Interfaces:**
- Consumes: `ParseError`.
- Produces: `FrequencyUnit { Hz, KHz, MHz, GHz }` with `multiplier(&self) -> i128`; `parse_frequency_hz(&str, FrequencyUnit) -> Result<i64, ParseError>`; `parse_frequency_list_hz(&str, FrequencyUnit) -> Result<Vec<i64>, ParseError>`; `dbw_to_watts`, `watts_to_dbw`, `dbm_to_watts`, `watts_to_dbm` (all `f64 -> f64`).

- [ ] **Step 1: Write the failing frequency and unit tests**

`tests/frequency.rs`:

```rust
use core_models::frequency::{parse_frequency_hz, parse_frequency_list_hz, FrequencyUnit};

#[test]
fn parses_mhz_with_comma_and_dot() {
    assert_eq!(parse_frequency_hz("145,500", FrequencyUnit::MHz).unwrap(), 145_500_000);
    assert_eq!(parse_frequency_hz("145.500 MHz", FrequencyUnit::Hz).unwrap(), 145_500_000);
}

#[test]
fn parses_ghz_and_khz() {
    assert_eq!(parse_frequency_hz("7,100", FrequencyUnit::GHz).unwrap(), 7_100_000_000);
    assert_eq!(parse_frequency_hz("12.5 kHz", FrequencyUnit::Hz).unwrap(), 12_500);
}

#[test]
fn rounds_sub_hz_precision_to_nearest_hz() {
    assert_eq!(
        parse_frequency_hz("145.123456789 MHz", FrequencyUnit::MHz).unwrap(),
        145_123_457
    );
    assert_eq!(parse_frequency_hz("0.000000001 GHz", FrequencyUnit::GHz).unwrap(), 1);
}

#[test]
fn rejects_zero_negative_and_garbage() {
    assert!(parse_frequency_hz("0", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("-1", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("abc", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("145.1.2", FrequencyUnit::MHz).is_err());
}

#[test]
fn parses_rrl_comma_separated_list_with_space() {
    let values = parse_frequency_list_hz("145,500, 145,600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_dot_decimal_bare_comma_list() {
    let values = parse_frequency_list_hz("145.500,145.600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_mixed_decimal_styles_with_comma_space() {
    let values = parse_frequency_list_hz("145,500, 145.600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_semicolon_and_newline_lists() {
    assert_eq!(
        parse_frequency_list_hz("7,100; 7,200\n7,300", FrequencyUnit::GHz).unwrap(),
        vec![7_100_000_000, 7_200_000_000, 7_300_000_000]
    );
}

#[test]
fn rejects_bare_comma_ambiguity() {
    assert!(parse_frequency_list_hz("145,500,145,600", FrequencyUnit::MHz).is_err());
}

#[test]
fn rejects_mixed_decimal_ambiguity() {
    assert!(parse_frequency_list_hz("145,500,145.600", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("145.500,145,600", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("1,234.5", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("145,500 145.600", FrequencyUnit::MHz).is_err());
}

#[test]
fn empty_list_is_empty() {
    assert_eq!(parse_frequency_list_hz("  ", FrequencyUnit::MHz).unwrap(), Vec::<i64>::new());
}
```

`tests/units.rs`:

```rust
use core_models::units::{dbm_to_watts, dbw_to_watts, watts_to_dbm, watts_to_dbw};

#[test]
fn power_conversions_match_known_values() {
    assert!((dbw_to_watts(0.0) - 1.0).abs() < 1e-12);
    assert!((dbw_to_watts(10.0) - 10.0).abs() < 1e-9);
    assert!((watts_to_dbw(10.0) - 10.0).abs() < 1e-9);
    assert!((dbm_to_watts(30.0) - 1.0).abs() < 1e-9);
    assert!((watts_to_dbm(1.0) - 30.0).abs() < 1e-9);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test frequency --test units`

Expected: compile error because the modules do not exist.

- [ ] **Step 3: Implement frequency parsing and power conversions**

Add `pub mod frequency;` and `pub mod units;` to `src/lib.rs`.

`parse_frequency_hz`:

1. Trim; if empty return `ParseError::Empty`.
2. Detect a case-insensitive `GHz`, `MHz`, `kHz`, or `Hz` suffix and let it override the default unit; strip the suffix and trim.
3. Remove all whitespace including NBSP. If both `,` and `.` are present, remove `,` as a thousands separator; otherwise replace `,` with `.`.
4. Require at most one `.`; both sides must be ASCII digits (an empty integer side is allowed for `.5`). Reject signs and any other characters.
5. Compute exactly with `i128`: `int * unit_multiplier + round(frac * unit_multiplier / 10^frac_digits)`, rounding half up. Reject more than 18 fraction digits with `ParseError::InvalidFrequency`. Reject total `<= 0` or `> i64::MAX`.

`parse_frequency_list_hz`:

1. Replace `\r\n` with `\n`, replace `;` and `|` with `\n`, split on `\n`.
2. For each non-empty segment, trim, then split on comma followed by whitespace (`,\s+`).
3. For each resulting part:
   - If it contains `.`, split on every bare `,`. Every non-empty subpart must itself contain a `.`; otherwise return `ParseError::AmbiguousFrequencyList(segment.to_string())`. This accepts dot-decimal lists such as `145.500,145.600` and rejects mixed styles such as `145,500,145.600`.
   - Otherwise, if it contains more than one comma, return `ParseError::AmbiguousFrequencyList(segment.to_string())`; a single comma is a decimal separator, and no comma means a single value.
4. Flatten in input order. Empty input returns an empty vector.

The rules above make `"145,500, 145,600"` two comma-decimal values, `"145.500,145.600"` two dot-decimal values, `"145,500, 145.600"` two mixed-style values, and `"145,500,145,600"`, `"145,500,145.600"`, `"145.500,145,600"`, `"1,234.5"`, and `"145,500 145.600"` ambiguity errors.

`units.rs`:

```rust
pub fn dbw_to_watts(dbw: f64) -> f64 { 10f64.powf(dbw / 10.0) }
pub fn watts_to_dbw(watts: f64) -> f64 { 10.0 * watts.log10() }
pub fn dbm_to_watts(dbm: f64) -> f64 { 10f64.powf(dbm / 10.0) / 1000.0 }
pub fn watts_to_dbm(watts: f64) -> f64 { 10.0 * (watts * 1000.0).log10() }
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test frequency --test units`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add frequency parsing and power conversions"
```

---

### Task 5: Date parsing and data cutoff

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/dates.rs`
- Test: `backend/crates/core-models/tests/dates.rs`

**Interfaces:**
- Consumes: `ParseError`, `chrono::NaiveDate`.
- Produces: `data_cutoff() -> NaiveDate`; `is_on_or_after_cutoff(NaiveDate) -> bool`; `parse_date(&str) -> Result<NaiveDate, ParseError>`; `parse_optional_date(&str) -> Result<Option<NaiveDate>, ParseError>`.

- [ ] **Step 1: Write the failing date tests**

`tests/dates.rs`:

```rust
use chrono::NaiveDate;
use core_models::dates::{data_cutoff, is_on_or_after_cutoff, parse_date, parse_optional_date};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn parses_excel_serials() {
    assert_eq!(parse_date("46023").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("45658").unwrap(), d(2025, 1, 1));
    assert_eq!(parse_date("46023.75").unwrap(), d(2026, 1, 1));
}

#[test]
fn parses_polish_and_iso_dates() {
    assert_eq!(parse_date("01.01.2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("1.1.2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026-01-01").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026/01/01").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("01/01/2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026-01-01T12:30:00Z").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("01.01.2026 12:30").unwrap(), d(2026, 1, 1));
}

#[test]
fn rejects_day_first_years_that_are_not_exactly_four_digits() {
    assert!(parse_date("01.01.26").is_err());
    assert!(parse_date("01.01.202").is_err());
    assert!(parse_date("01/01/26").is_err());
    assert!(parse_date("01/01/202").is_err());
}

#[test]
fn rejects_numeric_dates_above_the_excel_serial_cap() {
    assert!(parse_date("20260101").is_err());
    assert!(parse_date("202601").is_err());
    assert!(parse_date("2958466").is_err());
    assert!(parse_date("73416").is_err());
}

#[test]
fn parses_excel_serial_boundaries() {
    assert_eq!(parse_date("00001").unwrap(), d(1900, 1, 1));
    assert_eq!(parse_date("00059").unwrap(), d(1900, 2, 28));
    assert!(parse_date("00060").is_err());
    assert_eq!(parse_date("00061").unwrap(), d(1900, 3, 1));
    assert!(parse_date("00000").is_err());
    assert_eq!(parse_date("73415").unwrap(), d(2100, 12, 31));
}

#[test]
fn rejects_invalid_dates_and_fake_excel_leap_day() {
    assert!(parse_date("31.02.2026").is_err());
    assert!(parse_date("60").is_err());
    assert!(parse_date("2026").is_err());
    assert!(parse_date("").is_err());
    assert!(parse_date("2026-13-01").is_err());
}

#[test]
fn cutoff_is_2026_01_01() {
    assert_eq!(data_cutoff(), d(2026, 1, 1));
    assert!(!is_on_or_after_cutoff(d(2025, 12, 31)));
    assert!(is_on_or_after_cutoff(d(2026, 1, 1)));
}

#[test]
fn optional_date_treats_blank_and_dash_as_none() {
    assert_eq!(parse_optional_date("").unwrap(), None);
    assert_eq!(parse_optional_date(" - ").unwrap(), None);
    assert_eq!(parse_optional_date("01.01.2026").unwrap(), Some(d(2026, 1, 1)));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test dates`

Expected: compile error because `core_models::dates` does not exist.

- [ ] **Step 3: Implement date parsing**

Add `pub mod dates;` to `src/lib.rs`.

`parse_date`:

1. Trim; if empty return `ParseError::Empty`. Split off an optional time at the first `T` or space and keep the date part.
2. If the date part matches `^\d+(\.\d+)?$` **and the integer part has at least 5 digits**, treat it as an Excel serial:
   - Parse the integer part; reject `< 1`.
   - Reject serial `60` (Excel's non-existent 1900-02-29).
   - Reject serials above `73415` (2100-12-31) so compact numeric dates such as `20260101` and `202601` cannot become far-future dates.
   - Use base `1899-12-31` for serials `1..=59`, and `1899-12-30` for serials `>= 61`; add with `checked_add_days`.
   - Shorter numeric strings (for example `2026` or `60`) are not Excel serials and fall through to the date-format checks, where they fail.
3. Otherwise:
   - If the first four characters are digits and the fifth is `-` or `/`, parse as `%Y-%m-%d` or `%Y/%m/%d`.
   - Else if it contains `.`, split on `.` and require exactly three parts: day and month are one or two ASCII digits, and the year is exactly four ASCII digits. Build the date with `NaiveDate::from_ymd_opt`.
   - Else if it contains `/`, apply the same day-first rule with `/` separators.
   - Else return `ParseError::InvalidDate`.
   - Truncated years such as `01.01.26` and `01.01.202` are rejected instead of becoming ancient dates.
4. `data_cutoff()` returns `2026-01-01`; `is_on_or_after_cutoff` compares with `>=`.
5. `parse_optional_date` returns `None` for empty or `-`, otherwise `parse_date(...).map(Some)`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test dates`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add date parsing and data cutoff"
```

---

### Task 6: ITU emission code decoding

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/itu.rs`
- Test: `backend/crates/core-models/tests/itu.rs`

**Interfaces:**
- Consumes: `ParseError`, `Modulation`.
- Produces: `EmissionCode { raw: String, bandwidth_hz: Option<i32>, modulation_class: Option<char>, modulation: Modulation, nature: Option<String>, info: Option<String>, is_digital: Option<bool> }`; `parse_emission_code(&str) -> Result<EmissionCode, ParseError>`.

- [ ] **Step 1: Write the failing ITU tests**

`tests/itu.rs`:

```rust
use core_models::enums::Modulation;
use core_models::itu::{parse_emission_code, EmissionCode};

fn parse(s: &str) -> EmissionCode {
    parse_emission_code(s).unwrap()
}

#[test]
fn parses_standard_bandwidth_and_designator() {
    let code = parse("5K00A3EJN");
    assert_eq!(code.raw, "5K00A3EJN");
    assert_eq!(code.bandwidth_hz, Some(5_000));
    assert_eq!(code.modulation_class, Some('A'));
    assert_eq!(code.modulation, Modulation::Am);
    assert_eq!(code.nature.as_deref(), Some("3E"));
    assert_eq!(code.info.as_deref(), Some("JN"));
    assert_eq!(code.is_digital, Some(false));
}

#[test]
fn parses_all_real_airport_codes_without_panicking() {
    let codes = [
        "5K00A3EJN", "6K80A3EJN", "V1DBN", "V7DXX", "A8XXF", "A9WWF", "14K0G1D",
        "A3E", "A2D", "13K0A2D", "P0N", "12M0M1D", "J3E", "5K40J3E",
        "20M0A1DAN", "A9W", "20K0A9W", "6K00A3E", "32K3A7N", "A8N", "M7WAN",
    ];
    for raw in codes {
        let code = parse(raw);
        assert_eq!(code.raw, raw);
    }
}

#[test]
fn maps_itu_classes_to_platform_modulation() {
    assert_eq!(parse("A3E").modulation, Modulation::Am);
    assert_eq!(parse("F3E").modulation, Modulation::Fm);
    assert_eq!(parse("G1D").modulation, Modulation::Pm);
    assert_eq!(parse("J3E").modulation, Modulation::Ssb);
    assert_eq!(parse("P0N").modulation, Modulation::Pulse);
}

#[test]
fn non_standard_codes_degrade_to_unknown() {
    let v1 = parse("V1DBN");
    assert_eq!(v1.bandwidth_hz, None);
    assert_eq!(v1.modulation_class, Some('V'));
    assert_eq!(v1.modulation, Modulation::Unknown);
    assert_eq!(v1.nature.as_deref(), Some("1D"));
    assert_eq!(v1.info.as_deref(), Some("BN"));
    assert_eq!(v1.is_digital, None);

    let m7 = parse("M7WAN");
    assert_eq!(m7.bandwidth_hz, None);
    assert_eq!(m7.modulation, Modulation::Unknown);
    assert_eq!(m7.is_digital, None);
}

#[test]
fn parses_bandwidth_units_and_decimals() {
    assert_eq!(parse("14K0G1D").bandwidth_hz, Some(14_000));
    assert_eq!(parse("12M0M1D").bandwidth_hz, Some(12_000_000));
    assert_eq!(parse("20M0A1DAN").bandwidth_hz, Some(20_000_000));
    assert_eq!(parse("32K3A7N").bandwidth_hz, Some(32_300));
    assert_eq!(parse("6K80A3EJN").bandwidth_hz, Some(6_800));
}

#[test]
fn digital_inference_is_conservative() {
    assert_eq!(parse("A3E").is_digital, Some(false));
    assert_eq!(parse("A2D").is_digital, Some(true));
    assert_eq!(parse("G1D").is_digital, Some(true));
    assert_eq!(parse("A8XXF").is_digital, None);
    assert_eq!(parse("A8N").is_digital, None);
}

#[test]
fn normalizes_case_and_rejects_empty() {
    assert_eq!(parse(" 5k00a3ejn ").raw, "5K00A3EJN");
    assert!(parse_emission_code("   ").is_err());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test itu`

Expected: compile error because `core_models::itu` does not exist.

- [ ] **Step 3: Implement the emission-code decoder**

Add `pub mod itu;` to `src/lib.rs`.

`parse_emission_code`:

1. Trim and uppercase; empty input is `ParseError::Empty`.
2. Find the first ASCII letter. If it is one of `H`, `K`, `M`, `G`, the text before it is 1–4 digits, and the text immediately after it has 0–3 digits, parse a bandwidth:
   - digits before + `.` + digits after, multiplied by `H=1`, `K=1_000`, `M=1_000_000`, `G=1_000_000_000`.
   - Round to the nearest Hz with integer arithmetic. If the result does not fit `i32`, leave `bandwidth_hz = None` and treat the whole input as the designator.
   - The designator starts after the digits following the unit.
3. Otherwise `bandwidth_hz = None` and the whole input is the designator.
4. Designator: first character is `modulation_class` if it is an ASCII letter. The next two characters (only if both exist) are `nature`; any remaining characters are `info`. If fewer than two characters follow the class, `nature` and `info` are `None`.
5. `modulation`: `A→Am`, `F→Fm`, `G→Pm`, `J→Ssb`, `P→Pulse`, everything else `Unknown`.
6. `is_digital`: only when the class is one of `A,F,G,J,P` and `nature` exists: second nature character `D → Some(true)`, `E → Some(false)`, otherwise `None`. Non-standard classes never infer digital.
7. `raw` is the trimmed uppercase input.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test itu`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add ITU emission code decoding"
```

---

### Task 7: Station and channel draft models

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/models/mod.rs`
- Create: `backend/crates/core-models/src/models/station.rs`
- Test: `backend/crates/core-models/tests/station_models.rs`

**Interfaces:**
- Consumes: `Coordinate`, `ValidationError`, all relevant enums, `chrono::NaiveDate`.
- Produces: `StationDraft` and `ChannelDraft` with public fields, constructors, and `validate() -> Result<(), ValidationError>`; re-exported from `core_models::models`.

- [ ] **Step 1: Write the failing station-model tests**

`tests/station_models.rs`:

```rust
use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, LocationPrecision, Modulation, ModulationSource, SourceType, StationKind,
    StationStatus,
};
use core_models::models::{ChannelDraft, StationDraft};

#[test]
fn station_defaults_match_database_defaults() {
    let station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.occurrence_count, 1);
    assert!(station.channels.is_empty());
    assert_eq!(station.location, None);
}

#[test]
fn channel_defaults_match_database_defaults() {
    let channel = ChannelDraft::new(145_500_000);
    assert_eq!(channel.modulation, Modulation::Unknown);
    assert_eq!(channel.modulation_source, ModulationSource::None);
    assert_eq!(channel.channel_role, ChannelRole::Tx);
    assert_eq!(channel.status, StationStatus::Active);
    assert_eq!(channel.freq_rx_hz, None);
}

#[test]
fn location_null_requires_unknown_precision() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location_precision = LocationPrecision::Exact;
    assert!(station.validate().is_err());
    station.location_precision = LocationPrecision::Unknown;
    assert!(station.validate().is_ok());
}

#[test]
fn location_present_with_unknown_precision_is_allowed() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location = Some(Coordinate::new(52.0, 21.0).unwrap());
    station.location_precision = LocationPrecision::Unknown;
    assert!(station.validate().is_ok());
}

#[test]
fn rejects_invalid_validity_window() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.valid_from = Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
    station.valid_to = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert!(station.validate().is_err());
}

#[test]
fn point_b_requires_link_group_key() {
    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.point_b_location = Some(Coordinate::new(52.1, 21.1).unwrap());
    assert!(station.validate().is_err());
    station.link_group_key = Some("abc".into());
    assert!(station.validate().is_ok());
}

#[test]
fn point_b_rejects_blank_link_group_key() {
    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.point_b_location = Some(Coordinate::new(52.1, 21.1).unwrap());
    station.link_group_key = Some("   ".into());
    assert!(station.validate().is_err());
    station.link_group_key = Some("\t\n".into());
    assert!(station.validate().is_err());
}

#[test]
fn channel_validation_rejects_bad_frequencies_and_bandwidth() {
    let mut channel = ChannelDraft::new(0);
    assert!(channel.validate().is_err());
    channel.freq_tx_hz = 145_500_000;
    channel.freq_rx_hz = Some(0);
    assert!(channel.validate().is_err());
    channel.freq_rx_hz = Some(145_100_000);
    channel.bandwidth_hz = Some(0);
    assert!(channel.validate().is_err());
    channel.bandwidth_hz = Some(12_500);
    assert!(channel.validate().is_ok());
}

#[test]
fn station_validation_propagates_channel_errors() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.channels.push(ChannelDraft::new(0));
    assert!(station.validate().is_err());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test station_models`

Expected: compile error because `core_models::models` does not exist.

- [ ] **Step 3: Implement the station and channel drafts**

Add `pub mod models;` to `src/lib.rs`.

`src/models/mod.rs`:

```rust
pub mod station;

pub use station::{ChannelDraft, StationDraft};
```

`StationDraft` fields (all public):

```text
source_type: SourceType
source_record_id, permit_number, permit_status: Option<String>
operator_name: Option<String>
station_name: Option<String>
station_kind: StationKind
network_type: Option<String>
location: Option<Coordinate>
location_name: Option<String>
location_precision: LocationPrecision
teryt_code: Option<String>
coverage_radius_km: Option<f64>
point_b_location: Option<Coordinate>
link_group_key: Option<String>
link_length_km, link_bearing_deg: Option<f64>
callsign: Option<String>
status: StationStatus
valid_from, valid_to, first_seen_snapshot, last_seen_snapshot: Option<NaiveDate>
last_confirmed_at: Option<DateTime<Utc>>
data_quality: DataQuality
occurrence_count: u32
source_dataset, source_file, source_url, source_license: Option<String>
retrieved_at: Option<DateTime<Utc>>
channels: Vec<ChannelDraft>
```

`ChannelDraft` fields (all public):

```text
freq_tx_hz: i64
freq_rx_hz: Option<i64>
bandwidth_hz: Option<i32>
emission_code: Option<String>
modulation: Modulation
is_digital: Option<bool>
modulation_source: ModulationSource
erp_dbw, erp_watts, eirp_dbm: Option<f64>
antenna_height_agl, azimuth_deg, elevation_deg, antenna_gain_db: Option<f64>
polarization: Option<Polarization>
channel_role: ChannelRole
status: StationStatus
valid_from, valid_to, last_seen_snapshot: Option<NaiveDate>
```

Both structs derive `Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize`.

Constructors:

- `StationDraft::new(source_type, station_kind)` sets every `Option` to `None`, `location_precision = Unknown`, `status = Active`, `data_quality = Unknown`, `occurrence_count = 1`, and `channels = vec![]`.
- `ChannelDraft::new(freq_tx_hz)` sets every `Option` to `None`, `modulation = Unknown`, `modulation_source = None`, `channel_role = Tx`, and `status = Active`.

Validation:

- `StationDraft::validate`: `location.is_none()` with a precision other than `Unknown` → `MissingLocationPrecision`; `valid_to < valid_from` → `InvalidValidityWindow`; `point_b_location.is_some()` without a non-blank `link_group_key` (missing, empty, or whitespace-only) → `MissingLinkGroupKey`; `occurrence_count == 0` → `InvalidOccurrenceCount`; validate every channel and return the first error.
- `ChannelDraft::validate`: `freq_tx_hz <= 0` → `InvalidTxFrequency`; `freq_rx_hz <= 0` → `InvalidRxFrequency`; `bandwidth_hz <= 0` → `InvalidBandwidth`; invalid validity window → `InvalidValidityWindow`.

Drafts carry `operator_name`, not `operator_id`; the ingestor resolves the database ID. Keys and row hashes are not stored on drafts; Task 9 computes them. Source-only fields with no foundation column (for example RRL ground height) stay in `SourceDraft.raw`; do not add extra model fields for them.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test station_models`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add station and channel draft models"
```

---

### Task 8: Source and network-site draft models

**Files:**
- Modify: `backend/crates/core-models/src/models/mod.rs`
- Create: `backend/crates/core-models/src/models/source.rs`
- Create: `backend/crates/core-models/src/models/network_site.rs`
- Test: `backend/crates/core-models/tests/source_models.rs`

**Interfaces:**
- Consumes: `Coordinate`, `ValidationError`, `SourceType`, `NetworkType`, `StationStatus`, `chrono::NaiveDate`, `serde_json::Value`.
- Produces: `SourceDraft` and `NetworkSiteDraft` with public fields, constructors, and `validate() -> Result<(), ValidationError>`; re-exported from `core_models::models`.

- [ ] **Step 1: Write the failing source/network-site tests**

`tests/source_models.rs`:

```rust
use chrono::NaiveDate;
use core_models::enums::{NetworkType, SourceType, StationStatus};
use core_models::models::{NetworkSiteDraft, SourceDraft};
use serde_json::json;

#[test]
fn source_defaults_and_validation() {
    let mut source = SourceDraft::new(SourceType::Rrl, json!({"a": 1}));
    assert_eq!(source.occurrence_count, 1);
    assert!(source.validate().is_ok());
    source.occurrence_count = 0;
    assert!(source.validate().is_err());
}

#[test]
fn network_site_defaults_and_validation() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    assert_eq!(site.status, StationStatus::Active);
    assert!(site.validate().is_ok());

    site.band_min_hz = Some(2_100_000_000);
    site.band_max_hz = Some(1_800_000_000);
    assert!(site.validate().is_err());

    site.band_min_hz = Some(1_800_000_000);
    site.band_max_hz = Some(2_100_000_000);
    assert!(site.validate().is_ok());
}

#[test]
fn network_site_rejects_invalid_validity_window() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.valid_from = Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
    site.valid_to = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert!(site.validate().is_err());
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test source_models`

Expected: compile error because the types do not exist.

- [ ] **Step 3: Implement the source and network-site drafts**

Extend `src/models/mod.rs`:

```rust
pub mod network_site;
pub mod source;
pub mod station;

pub use network_site::NetworkSiteDraft;
pub use source::SourceDraft;
pub use station::{ChannelDraft, StationDraft};
```

`SourceDraft` fields (all public):

```text
source_type: SourceType
source_record_id, source_dataset, source_file, source_url, source_license: Option<String>
retrieved_at: Option<DateTime<Utc>>
raw: serde_json::Value
occurrence_count: u32
```

`NetworkSiteDraft` fields (all public):

```text
source_type: SourceType
source_record_id, permit_number: Option<String>
operator_name: Option<String>
network_type: NetworkType
band_min_hz, band_max_hz, center_hz: Option<i64>
site_ref: Option<String>
location: Option<Coordinate>
location_name: Option<String>
teryt_code: Option<String>
status: StationStatus
valid_from, valid_to, last_seen_snapshot: Option<NaiveDate>
source_dataset, source_file, source_url, source_license: Option<String>
retrieved_at: Option<DateTime<Utc>>
```

Both derive `Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize`.

Constructors:

- `SourceDraft::new(source_type, raw)` sets provenance fields to `None` and `occurrence_count = 1`.
- `NetworkSiteDraft::new(source_type, network_type)` sets every `Option` to `None` and `status = Active`.

Validation:

- `SourceDraft::validate`: `occurrence_count == 0` → `InvalidOccurrenceCount`.
- `NetworkSiteDraft::validate`: both band edges present with `band_min_hz > band_max_hz` → `InvalidBandRange`; invalid validity window → `InvalidValidityWindow`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test source_models`

Expected: all tests pass.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add source and network site draft models"
```

---

### Task 9: Canonical keys and hashes

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/keys.rs`
- Test: `backend/crates/core-models/tests/keys.rs`

**Interfaces:**
- Consumes: all draft models, `Coordinate`, `sha2`, `hex`, `serde_json`, text normalizers.
- Produces: `business_key(&StationDraft) -> String`; `channel_key(&ChannelDraft) -> String`; `station_row_hash(&StationDraft) -> String`; `channel_row_hash(&ChannelDraft) -> String`; `source_row_hash(&SourceDraft) -> String`; `network_site_business_key(&NetworkSiteDraft) -> String`; `network_site_row_hash(&NetworkSiteDraft) -> String`; `link_group_key(Option<&str>, Coordinate, Coordinate) -> String`; `canonical_link_endpoints(Coordinate, Coordinate) -> (Coordinate, Coordinate)`.

- [ ] **Step 1: Write the failing key tests**

`tests/keys.rs`:

```rust
use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, LocationPrecision, NetworkType, SourceType, StationKind,
};
use core_models::keys::{
    business_key, canonical_link_endpoints, channel_key, channel_row_hash, link_group_key,
    network_site_business_key, network_site_row_hash, source_row_hash, station_row_hash,
};
use core_models::models::{ChannelDraft, NetworkSiteDraft, SourceDraft, StationDraft};
use serde_json::json;

fn station() -> StationDraft {
    let mut s = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    s.station_name = Some("Radio Łódź".into());
    s.permit_number = Some("ABC/1/2026".into());
    s.location = Some(Coordinate::new(51.759, 19.456).unwrap());
    s.location_precision = LocationPrecision::Exact;
    s.channels = vec![ChannelDraft::new(145_500_000)];
    s
}

fn radiolink(a: Coordinate, b: Coordinate) -> StationDraft {
    let mut s = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    s.permit_number = Some("RL/2026/1".into());
    s.location = Some(a);
    s.location_precision = LocationPrecision::Exact;
    s.point_b_location = Some(b);
    s.link_group_key = Some(link_group_key(Some("RL/2026/1"), a, b));
    s.channels = vec![ChannelDraft::new(7_100_000_000), ChannelDraft::new(7_200_000_000)];
    s
}

#[test]
fn golden_business_and_channel_keys_are_stable() {
    assert_eq!(
        business_key(&station()),
        "5033c8657349b9b11a5815ce3c6a41ece594f8fab7946c5af2ebd694a18f74ad"
    );
    assert_eq!(
        channel_key(&ChannelDraft::new(145_500_000)),
        "d82cfea1d5c17bef4b8cba20d061cf67e9843407457423ef50c8b53a65bf4f8d"
    );
}

#[test]
fn golden_station_row_hash_is_stable() {
    assert_eq!(
        station_row_hash(&station()),
        "ce496e8bcc6e05e088cc7c893d69bb6adf69f5b8f78977fd6bd2540771965d32"
    );
}

#[test]
fn hashes_are_lowercase_sha256_hex() {
    let key = business_key(&station());
    assert_eq!(key.len(), 64);
    assert!(key.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
}

#[test]
fn business_key_is_stable_across_whitespace_and_case() {
    let a = station();
    let mut b = a.clone();
    b.station_name = Some("  RADIO   ŁÓDŹ ".into());
    b.permit_number = Some("  ABC/1/2026 ".into());
    assert_eq!(business_key(&a), business_key(&b));
}

#[test]
fn business_key_uses_callsign_for_amateur_stations() {
    let mut a = StationDraft::new(SourceType::Amateur, StationKind::Repeater);
    a.callsign = Some("SP5ABC".into());
    a.location_name = Some("Warszawa".into());
    let mut b = a.clone();
    b.callsign = Some("SP5XYZ".into());
    assert_ne!(business_key(&a), business_key(&b));
}

#[test]
fn source_record_id_is_only_a_fallback() {
    let mut a = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    a.station_name = Some("Site A".into());
    a.source_record_id = Some("1".into());
    let mut b = a.clone();
    b.source_record_id = Some("2".into());
    assert_eq!(business_key(&a), business_key(&b));

    let mut c = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    c.source_record_id = Some("1".into());
    let mut d = c.clone();
    d.source_record_id = Some("2".into());
    assert_ne!(business_key(&c), business_key(&d));
}

#[test]
fn channel_key_depends_on_technical_fields() {
    let a = ChannelDraft::new(145_500_000);
    let mut b = a.clone();
    b.azimuth_deg = Some(90.0);
    assert_ne!(channel_key(&a), channel_key(&b));
    b.azimuth_deg = None;
    b.channel_role = ChannelRole::Link;
    assert_ne!(channel_key(&a), channel_key(&b));
}

#[test]
fn station_row_hash_ignores_channel_order_and_provenance() {
    let mut a = station();
    a.channels = vec![ChannelDraft::new(145_500_000), ChannelDraft::new(145_600_000)];
    let mut b = a.clone();
    b.channels.reverse();
    b.occurrence_count = 9;
    b.source_file = Some("other.csv".into());
    assert_eq!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn station_row_hash_changes_when_technical_data_changes() {
    let a = station();
    let mut b = a.clone();
    b.channels[0].freq_tx_hz = 145_700_000;
    assert_ne!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn station_row_hash_covers_channel_fields_outside_channel_key() {
    let a = station();
    let mut b = a.clone();
    b.channels[0].emission_code = Some("5K00A3EJN".into());
    assert_ne!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn channel_row_hash_changes_on_emission_code_but_ignores_last_seen() {
    let mut a = ChannelDraft::new(145_500_000);
    a.emission_code = Some("5K00A3EJN".into());
    let mut b = a.clone();
    b.last_seen_snapshot = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert_eq!(channel_row_hash(&a), channel_row_hash(&b));
    b.emission_code = Some("6K80A3EJN".into());
    assert_ne!(channel_row_hash(&a), channel_row_hash(&b));
}

#[test]
fn source_row_hash_is_stable_for_json_key_order() {
    let a = SourceDraft::new(SourceType::Rrl, json!({"a": 1, "b": 2}));
    let b = SourceDraft::new(SourceType::Rrl, json!({"b": 2, "a": 1}));
    assert_eq!(source_row_hash(&a), source_row_hash(&b));
    let c = SourceDraft::new(SourceType::Rrl, json!({"a": 1, "b": 3}));
    assert_ne!(source_row_hash(&a), source_row_hash(&c));
}

#[test]
fn link_group_key_is_order_independent() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    assert_eq!(link_group_key(Some("ABC/1"), a, b), link_group_key(Some("ABC/1"), b, a));
    assert_ne!(link_group_key(Some("ABC/1"), a, b), link_group_key(Some("ABC/2"), a, b));
}

#[test]
fn canonical_link_endpoints_are_order_independent() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    assert_eq!(canonical_link_endpoints(a, b), canonical_link_endpoints(b, a));
    assert_eq!(canonical_link_endpoints(a, b), (a, b), "the lower endpoint should come first");
}

#[test]
fn reversed_radiolink_rows_share_business_key_and_row_hash() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    let ab = radiolink(a, b);
    let ba = radiolink(b, a);
    assert_eq!(business_key(&ab), business_key(&ba));
    assert_eq!(station_row_hash(&ab), station_row_hash(&ba));
}

#[test]
fn network_site_keys_are_deterministic() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.site_ref = Some("WAW123".into());
    site.location = Some(Coordinate::new(52.1, 21.1).unwrap());
    let mut other = site.clone();
    other.location_name = Some("Warszawa".into());
    assert_eq!(network_site_business_key(&site), network_site_business_key(&other));
    assert_ne!(network_site_row_hash(&site), network_site_row_hash(&other));
}

#[test]
fn non_finite_numeric_values_do_not_panic() {
    let mut s = station();
    s.coverage_radius_km = Some(f64::NAN);
    assert_eq!(business_key(&s).len(), 64);
    assert_eq!(station_row_hash(&s).len(), 64);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test keys`

Expected: compile error because `core_models::keys` does not exist.

- [ ] **Step 3: Implement canonical keys and hashes**

Add `pub mod keys;` to `src/lib.rs`.

Canonical hashing: build a `Vec<Option<String>>` in the exact field order below, serialize it with `serde_json::to_vec`, SHA-256 the bytes, and return lowercase hex. Optional values become `null`; strings are normalized as specified. Numeric fields are formatted as fixed-decimal strings: coordinates 6 places, dBW/kW/dBm/dB/degrees 2 places, link length 3 places. `-0.0` is formatted as `0.0`. Non-finite values are formatted by Rust (`NaN`/`inf`), not panicked.

`business_key(&StationDraft)` fields, in order:

1. `source_type`
2. normalized `permit_number`
3. normalized `station_name`
4. `station_kind`
5. normalized callsign (uppercase)
6. normalized `location_name`
7. latitude 6dp, or `None` when the normalized `link_group_key` is present
8. longitude 6dp, or `None` when the normalized `link_group_key` is present
9. `coverage_radius_km` 2dp
10. normalized `link_group_key`
11. fallback: normalized `source_record_id` only when permit, name, callsign, location name, location, and link group are all absent; otherwise `None`

When `link_group_key` is present it is the station identity: endpoint coordinates are omitted so AB and BA rows for the same link share a business key. Non-link station keys keep their coordinates.

`channel_key(&ChannelDraft)` fields, in order: `freq_tx_hz`, `freq_rx_hz`, `bandwidth_hz`, `azimuth_deg` 2dp, `antenna_height_agl` 2dp, `polarization`, `channel_role`.

`station_row_hash(&StationDraft)` fields, in order:

1. `source_type`
2. normalized `source_record_id`
3. normalized `permit_number`
4. normalized `permit_status`
5. normalized `operator_name`
6. normalized `station_name`
7. `station_kind`
8. normalized `network_type`
9. latitude 6dp
10. longitude 6dp
11. normalized `location_name`
12. `location_precision`
13. normalized `teryt_code`
14. `coverage_radius_km` 2dp
15. point B latitude 6dp
16. point B longitude 6dp
17. normalized `link_group_key`
18. `link_length_km` 3dp
19. `link_bearing_deg` 2dp
20. normalized callsign
21. `status`
22. `valid_from` (`YYYY-MM-DD`)
23. `valid_to`
24. `data_quality`
25. each channel's `channel_row_hash`, sorted lexicographically, appended as extra fields

When `link_group_key` is present and both `location` and `point_b_location` are set, replace the endpoint pair with `canonical_link_endpoints(location, point_b_location)` before formatting fields 9, 10, 15, and 16. This makes AB and BA rows hash identically; non-link station hashes keep their original coordinates.

Excluded from `station_row_hash`: `first_seen_snapshot`, `last_seen_snapshot`, `last_confirmed_at`, `occurrence_count`, all source provenance fields, `business_key`, and `row_hash`.

`channel_row_hash(&ChannelDraft)` fields, in order: `freq_tx_hz`, `freq_rx_hz`, `bandwidth_hz`, uppercase trimmed `emission_code`, `modulation`, `is_digital`, `modulation_source`, `erp_dbw` 2dp, `erp_watts` 2dp, `eirp_dbm` 2dp, `antenna_height_agl` 2dp, `azimuth_deg` 2dp, `elevation_deg` 2dp, `antenna_gain_db` 2dp, `polarization`, `channel_role`, `status`, `valid_from`, `valid_to`. Excluded: `last_seen_snapshot`.

`source_row_hash(&SourceDraft)`: SHA-256 of `serde_json::to_vec(&source.raw)`, lowercase hex. Do not include provenance or `occurrence_count`.

`network_site_business_key(&NetworkSiteDraft)` fields, in order: `source_type`, normalized `permit_number`, `network_type`, normalized `site_ref`, latitude 6dp, longitude 6dp, fallback normalized `source_record_id` only when permit, site ref, and location are all absent.

`network_site_row_hash(&NetworkSiteDraft)` fields, in order: `source_type`, normalized `source_record_id`, normalized `permit_number`, normalized `operator_name`, `network_type`, `band_min_hz`, `band_max_hz`, `center_hz`, normalized `site_ref`, latitude 6dp, longitude 6dp, normalized `location_name`, normalized `teryt_code`, `status`, `valid_from`, `valid_to`.

`link_group_key(permit, a, b)`: normalize the permit; order the two endpoints by `((lat * 1_000_000.0).round() as i64, (lon * 1_000_000.0).round() as i64)` ascending; fields are permit, endpoint A lat 6dp, endpoint A lon 6dp, endpoint B lat 6dp, endpoint B lon 6dp.

`canonical_link_endpoints(a, b)`: return the pair ordered by the same rounded-microdegree rule, lower-first. This is the public helper Step 3 uses to treat AB and BA rows as one link; `link_group_key` and `station_row_hash` both use it.

The golden values in the test pin this exact JSON-array encoding and field order. If the implementation changes the field order or normalization, update the golden test only as a deliberate re-keying decision.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test keys`

Expected: all tests pass, including the three golden hashes.

- [ ] **Step 5: Format, lint, and run the crate tests**

Run: `cargo fmt --all --check && cargo clippy -p core-models --all-targets -- -D warnings && cargo test -p core-models`

Expected: all pass.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add canonical keys and row hashes"
```

---

### Task 10: Deduplication and real-source fixture integration

**Files:**
- Modify: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/core-models/src/dedup.rs`
- Test: `backend/crates/core-models/tests/dedup.rs`
- Test: `backend/crates/core-models/tests/fixtures.rs`

**Interfaces:**
- Consumes: all models, keys, parsers.
- Produces: `deduplicate_stations(Vec<StationDraft>) -> Vec<StationDraft>`; `deduplicate_sources(Vec<SourceDraft>) -> Vec<SourceDraft>`; `deduplicate_network_sites(Vec<NetworkSiteDraft>) -> Vec<NetworkSiteDraft>`.

- [ ] **Step 1: Write the failing dedup and fixture tests**

`tests/dedup.rs`:

```rust
use core_models::coords::Coordinate;
use core_models::dedup::{deduplicate_network_sites, deduplicate_sources, deduplicate_stations};
use core_models::enums::{LocationPrecision, NetworkType, SourceType, StationKind};
use core_models::keys::link_group_key;
use core_models::models::{ChannelDraft, NetworkSiteDraft, SourceDraft, StationDraft};
use serde_json::json;

fn station(name: &str) -> StationDraft {
    let mut s = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    s.station_name = Some(name.into());
    s.channels = vec![ChannelDraft::new(145_500_000)];
    s
}

fn radiolink(a: Coordinate, b: Coordinate) -> StationDraft {
    let mut s = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    s.permit_number = Some("RL/2026/1".into());
    s.location = Some(a);
    s.location_precision = LocationPrecision::Exact;
    s.point_b_location = Some(b);
    s.link_group_key = Some(link_group_key(Some("RL/2026/1"), a, b));
    s.channels = vec![ChannelDraft::new(7_100_000_000)];
    s
}

#[test]
fn reversed_radiolink_rows_are_collapsed_as_one_station() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    let out = deduplicate_stations(vec![radiolink(a, b), radiolink(b, a)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].occurrence_count, 2);
}

#[test]
fn exact_station_duplicates_are_collapsed_and_counted() {
    let out = deduplicate_stations(vec![station("Site A"), station("Site A"), station("Site B")]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].station_name.as_deref(), Some("Site A"));
    assert_eq!(out[0].occurrence_count, 2);
    assert_eq!(out[1].occurrence_count, 1);
}

#[test]
fn same_business_key_with_different_row_hash_is_not_collapsed() {
    let a = station("Site A");
    let mut b = station("Site A");
    b.channels[0].freq_tx_hz = 145_600_000;
    assert_eq!(deduplicate_stations(vec![a, b]).len(), 2);
}

#[test]
fn source_duplicates_are_collapsed_by_identity_and_raw_hash() {
    let a = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,500"}));
    let b = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,500"}));
    let mut c = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,600"}));
    c.source_record_id = Some("1".into());
    let out = deduplicate_sources(vec![a, b, c]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].occurrence_count, 2);
}

#[test]
fn network_site_exact_duplicates_are_collapsed() {
    let mut a = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    a.site_ref = Some("WAW123".into());
    let b = a.clone();
    assert_eq!(deduplicate_network_sites(vec![a, b]).len(), 1);
}

#[test]
fn empty_inputs_produce_empty_outputs() {
    assert!(deduplicate_stations(vec![]).is_empty());
    assert!(deduplicate_sources(vec![]).is_empty());
    assert!(deduplicate_network_sites(vec![]).is_empty());
}
```

`tests/fixtures.rs`:

```rust
use core_models::coords::{parse_coordinate_dms, parse_packed_coordinate};
use core_models::enums::{
    ChannelRole, LocationPrecision, ModulationSource, NetworkType, SourceType, StationKind,
};
use core_models::frequency::{parse_frequency_hz, parse_frequency_list_hz, FrequencyUnit};
use core_models::itu::parse_emission_code;
use core_models::keys::{business_key, channel_key, link_group_key, network_site_business_key};
use core_models::models::{ChannelDraft, NetworkSiteDraft, StationDraft};

#[test]
fn rrl_station_with_frequency_list_builds_three_channels() {
    let freqs = parse_frequency_list_hz("145,500, 145,600, 145,700", FrequencyUnit::MHz).unwrap();
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location = Some(parse_coordinate_dms("51N02'21\"", "21E03'40\"").unwrap());
    station.location_precision = LocationPrecision::Exact;
    station.channels = freqs.into_iter().map(ChannelDraft::new).collect();
    assert_eq!(station.channels.len(), 3);
    station.validate().unwrap();
    assert_eq!(business_key(&station).len(), 64);
}

#[test]
fn radiolink_reverse_rows_share_link_group_key() {
    let a = parse_coordinate_dms("54N20'45.3''", "18E43'49.2''").unwrap();
    let b = parse_coordinate_dms("54N21'10.0''", "18E44'00.0''").unwrap();
    let key_ab = link_group_key(Some("RL/2026/1"), a, b);
    assert_eq!(key_ab, link_group_key(Some("RL/2026/1"), b, a));

    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.location = Some(a);
    station.location_precision = LocationPrecision::Exact;
    station.point_b_location = Some(b);
    station.link_group_key = Some(key_ab);
    station.channels = vec![ChannelDraft::new(7_100_000_000), ChannelDraft::new(7_200_000_000)];
    assert_eq!(station.channels.len(), 2);
    let keys: std::collections::HashSet<_> = station.channels.iter().map(channel_key).collect();
    assert_eq!(keys.len(), 2);
    station.validate().unwrap();
}

#[test]
fn airport_packed_dms_and_itu_code_compose() {
    let coord = parse_packed_coordinate("501920", "212744").unwrap();
    let emission = parse_emission_code("5K00A3EJN").unwrap();
    let mut channel = ChannelDraft::new(118_100_000);
    channel.emission_code = Some(emission.raw.clone());
    channel.bandwidth_hz = emission.bandwidth_hz;
    channel.modulation = emission.modulation;
    channel.modulation_source = ModulationSource::Itu;
    channel.is_digital = emission.is_digital;

    let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
    station.location = Some(coord);
    station.location_precision = LocationPrecision::PackedDms;
    station.channels = vec![channel];
    station.validate().unwrap();
}

#[test]
fn broadcast_station_with_36_directions_has_unique_channel_keys() {
    let mut station = StationDraft::new(SourceType::BroadcastTv, StationKind::Broadcast);
    station.location = Some(parse_coordinate_dms("49N51'00\"", "19E19'41\"").unwrap());
    station.location_precision = LocationPrecision::Exact;
    for i in 0..36 {
        let mut channel = ChannelDraft::new(474_000_000);
        channel.azimuth_deg = Some((i * 10) as f64);
        channel.channel_role = ChannelRole::Broadcast;
        station.channels.push(channel);
    }
    let keys: std::collections::HashSet<_> = station.channels.iter().map(channel_key).collect();
    assert_eq!(keys.len(), 36);
    station.validate().unwrap();
}

#[test]
fn pwp_station_with_packed_dms_and_ghz_channel() {
    let coord = parse_packed_coordinate("500828", "192405").unwrap();
    let freq = parse_frequency_hz("7,100", FrequencyUnit::GHz).unwrap();
    let mut station = StationDraft::new(SourceType::Pwp, StationKind::Fb);
    station.location = Some(coord);
    station.location_precision = LocationPrecision::PackedDms;
    station.teryt_code = Some("140000".into());
    station.coverage_radius_km = Some(10.0);
    station.channels = vec![ChannelDraft::new(freq)];
    station.validate().unwrap();
    assert_eq!(station.channels[0].freq_tx_hz, 7_100_000_000);
}

#[test]
fn gsm_network_site_has_no_station_channels() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.site_ref = Some("WAW123".into());
    site.location = Some(parse_coordinate_dms("52N04'44\"", "21E04'59\"").unwrap());
    site.validate().unwrap();
    assert_eq!(network_site_business_key(&site).len(), 64);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p core-models --test dedup --test fixtures`

Expected: compile error because `core_models::dedup` does not exist.

- [ ] **Step 3: Implement deduplication**

Add `pub mod dedup;` to `src/lib.rs`.

- `deduplicate_stations`: group by `(business_key, station_row_hash)`, sum `occurrence_count` with `saturating_add`, keep the first draft and its channel list, preserve first-occurrence order.
- `deduplicate_sources`: group by `(source_type, source_record_id.unwrap_or_default(), source_row_hash)`, sum `occurrence_count` with `saturating_add`, keep the first draft, preserve first-occurrence order.
- `deduplicate_network_sites`: group by `(network_site_business_key, network_site_row_hash)`, keep the first draft, preserve first-occurrence order. Network sites have no occurrence counter.

Use `std::collections::HashMap` for the first-seen index and a `Vec` for output order. Do not merge rows with the same business key but different row hashes; those are updates, not duplicates.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p core-models --test dedup --test fixtures`

Expected: all tests pass.

- [ ] **Step 5: Run the full crate and workspace checks**

Run:

```bash
cargo fmt --all --check
cargo clippy -p core-models --all-targets -- -D warnings
cargo test -p core-models
cargo test --workspace
```

Expected: all pass; no other crate changed behavior.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/core-models
git commit -m "feat: add dedup helpers and real-source fixtures"
```

---

## Execution Handoff

This plan produces a pure `core-models` library with no database, network, or ingestion code. It is the contract Step 3 (`uke-ingestor`) will consume: parsers for the real 2026 field formats, draft models that mirror the database schema, stable SHA-256 keys/hashes, and exact-row dedup with occurrence counts.

After this plan, the next plans are:

1. `uke-ingestor` — dane.gov.pl client, RRL/broadcast/amateur/airport/PWP/radiolink/GSM row parsers, diff engine, S3 archive.
2. `api-server + rf-engine` — MVT, scanner, history, LOS, CHIRP.
3. `frontend` — Vite 8 + React 19 + MapLibre 6 + OpenFreeMap `dark`, drawer, time-travel, export, admin.
4. `live-workers + watchdog` — BrandMeister, FM Poland, SondeHub, WebSDR, alerts.

Do not start Step 3 until `cargo test --workspace` is green and the `core-models` golden-key tests pass.
