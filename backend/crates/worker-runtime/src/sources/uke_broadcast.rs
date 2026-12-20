//! Shared UKE broadcast permit adapter (DAB+ and DVB-T/T2).
//!
//! The source is a UKE radio-permit snapshot on dane.gov.pl. The ZIP contains
//! `<zip_prefix>_r_*.csv` (latest decision per station) and
//! `<zip_prefix>_h_*.csv` (full decision history). Both are CP1250,
//! semicolon-delimited CSVs with decimal commas, `DD.MM.YYYY` dates and DMS
//! coordinates.
//!
//! `_R` is not a complete current view: it can omit a still-valid regular
//! decision when a newer experimental decision exists (MUXRL Warszawa). The
//! adapter therefore unions both files, deduplicates rows independent of the
//! `Lp.` row number, applies `Uchylenie` revocations, and selects the latest
//! active decision per `(site, mux, block, regular|experimental)`.
//!
//! UKE publishes transmitter permits, not ensembles or services. EId, SId,
//! ONID/NID/TSID and LCN are never inferred; they stay null. The `Województwo`
//! field is normalized to canonical lower-case Polish names because the API
//! filter uses those, while UKE mixes `ŚLĄSKIE`/`SLASKIE` and similar spellings.
//!
//! Every stored `raw` object carries a `_provenance` member with the source
//! key, licence and attribution. The `broadcast_*` tables also link to
//! `source_catalog`; the duplicated `raw` metadata keeps JSONB exports and
//! cached rows attributable without a join.
//!
//! All source-specific values and classification rules live in
//! [`BroadcastProfile`]. The DAB wrapper pins [`DAB_PROFILE`]; the DVB profile
//! is added by the DVB worker without changing this engine.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use core_models::coords::parse_coordinate_dms;
use core_models::dates::parse_optional_date;
use encoding_rs::{Encoding, WINDOWS_1250};
use reqwest::header::USER_AGENT;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const REQUEST_TIMEOUT_SECS: u64 = 120;

/// Explicit per-run request cap: resources listing plus one ZIP download.
pub const MAX_REQUESTS_PER_RUN: usize = 2;
const MAX_ZIP_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CSV_BYTES: u64 = 16 * 1024 * 1024;

/// Poland's bounding box. Coordinates outside it are skipped, never stored.
const MIN_LON: f64 = 13.5;
const MAX_LON: f64 = 24.5;
const MIN_LAT: f64 = 48.5;
const MAX_LAT: f64 = 55.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadcastKind {
    Dab,
    Dvb,
}

/// Source-specific values and classification rules shared by the UKE
/// broadcast adapters.
#[derive(Debug, Clone, Copy)]
pub struct BroadcastProfile {
    pub source_key: &'static str,
    pub license: &'static str,
    pub attribution: &'static str,
    pub resources_url: &'static str,
    pub user_agent: &'static str,
    pub zip_prefix: &'static str,
    pub title_prefix: &'static str,
    pub dataset_label: &'static str,
    pub default_bandwidth_hz: i32,
    pub kind: BroadcastKind,
}

pub const DAB_PROFILE: BroadcastProfile = BroadcastProfile {
    source_key: "UKE_DAB",
    license: "CC BY 4.0",
    attribution: "Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.",
    resources_url: "https://api.dane.gov.pl/1.4/datasets/723/resources?per_page=100",
    user_agent: "rf-platform-uke-dab/0.1",
    zip_prefix: "pozwolenia_dab",
    title_prefix: "wykazy pozwole",
    dataset_label: "UKE DAB+",
    default_bandwidth_hz: 1_536_000,
    kind: BroadcastKind::Dab,
};

pub const DVB_PROFILE: BroadcastProfile = BroadcastProfile {
    source_key: "UKE_DVB",
    license: "CC BY 4.0",
    attribution: "Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.",
    resources_url: "https://api.dane.gov.pl/1.4/datasets/994/resources?per_page=100",
    user_agent: "rf-platform-uke-dvb/0.1",
    zip_prefix: "pozwolenia_ntc",
    // The DVB dataset title is singular: "Wykaz pozwoleń radiowych dla
    // stacji telewizyjnych...", unlike the DAB "Wykazy pozwoleń...".
    title_prefix: "wykaz pozwole",
    dataset_label: "UKE DVB-T/T2",
    default_bandwidth_hz: 8_000_000,
    kind: BroadcastKind::Dvb,
};

impl BroadcastProfile {
    pub fn provenance(&self) -> Value {
        json!({
            "source_key": self.source_key,
            "license": self.license,
            "attribution": self.attribution,
        })
    }

    pub fn network_key(&self, label: &str) -> String {
        match self.kind {
            BroadcastKind::Dab => format!("dab:{}", slug(label)),
            BroadcastKind::Dvb => {
                let slugged = slug(label);
                if matches!(
                    slugged.as_str(),
                    "mux1"
                        | "mux2"
                        | "mux3"
                        | "mux4"
                        | "mux6"
                        | "mux8"
                        | "muxl1"
                        | "muxl2"
                        | "muxl3"
                        | "muxl4"
                        | "muxl5"
                        | "muxl6"
                        | "muxl7"
                        | "mux-litwa"
                        | "5g-broadcast-eksperyment"
                        | "dvb-t2-eksperyment"
                ) {
                    format!("dvb:{slugged}")
                } else {
                    tracing::warn!(
                        label,
                        "unknown UKE DVB multiplex label; using its slug as the network key"
                    );
                    format!("dvb:{slugged}")
                }
            }
        }
    }

    pub fn scope_for_key(&self, key: &str) -> &'static str {
        match self.kind {
            BroadcastKind::Dab => {
                if key == "dab:muxr3" {
                    "national"
                } else if key.contains("exp") {
                    "experimental"
                } else {
                    "local"
                }
            }
            BroadcastKind::Dvb => {
                if key == "dvb:mux-litwa" {
                    "cross_border"
                } else if key.contains("eksperyment") {
                    "experimental"
                } else if key.starts_with("dvb:muxl") {
                    "local"
                } else {
                    "national"
                }
            }
        }
    }

    pub fn is_experimental(&self, status: &str, label: &str) -> bool {
        let status = status.to_lowercase();
        let label = label.to_lowercase();
        match self.kind {
            BroadcastKind::Dab => status.contains("eksperym") || label.contains("exp"),
            BroadcastKind::Dvb => status.contains("eksperym") || label.contains("eksp"),
        }
    }

    pub fn canonical_system(&self, raw: &str) -> Result<String> {
        let system = raw.trim();
        let canonical = match self.kind {
            BroadcastKind::Dab => system.eq_ignore_ascii_case("T-DAB").then_some("T-DAB"),
            BroadcastKind::Dvb => ["DVB-T2", "DVB-T/T2", "DVB-T", "5G Broadcast"]
                .into_iter()
                .find(|candidate| system.eq_ignore_ascii_case(candidate)),
        };
        canonical.map(str::to_string).ok_or_else(|| {
            anyhow!(
                "{} row has unexpected system {system:?}",
                self.dataset_label
            )
        })
    }

    pub fn standard_for_system(&self, system: &str) -> &'static str {
        match self.kind {
            BroadcastKind::Dab => "DAB",
            BroadcastKind::Dvb => match system {
                "DVB-T2" => "DVB-T2",
                "DVB-T/T2" => "DVB-T/T2",
                "DVB-T" => "DVB-T",
                "5G Broadcast" => "5G_BROADCAST",
                _ => "DVB-T/T2",
            },
        }
    }

    fn default_system(&self) -> &'static str {
        match self.kind {
            BroadcastKind::Dab => "T-DAB",
            BroadcastKind::Dvb => "DVB-T/T2",
        }
    }
}

/// One parsed UKE broadcast permit row from `_r` or `_h`.
#[derive(Debug, Clone)]
pub struct PermitRow {
    pub status: String,
    pub experimental: bool,
    pub decision_number: String,
    pub decision_date: Option<NaiveDate>,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub applicant: Option<String>,
    pub mux_label: String,
    pub block: String,
    pub frequency_hz: i64,
    pub bandwidth_hz: i32,
    pub station_name: String,
    pub location_text: Option<String>,
    pub voivodeship: Option<String>,
    pub antenna_type: Option<String>,
    pub antenna_configuration: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub site_height_amsl_m: Option<f64>,
    pub antenna_height_agl_m: Option<f64>,
    pub polarization: Option<String>,
    pub system: String,
    pub erp_dbw: Option<f64>,
    pub erp_watts: Option<f64>,
    pub characteristic: Option<String>,
    pub radiation_pattern: Option<Vec<f64>>,
    pub external_id: String,
    pub raw: Value,
}

impl PermitRow {
    pub fn is_revocation(&self) -> bool {
        self.status.to_lowercase().contains("uchyl")
    }

    /// `Uchylenie w części` removes only part of a decision. Without a target
    /// field the adapter cannot know which antenna/parameter was removed, so
    /// it never treats a partial revocation as a full decision revocation.
    pub fn is_partial_revocation(&self) -> bool {
        let status = self.status.to_lowercase();
        status.contains("uchyl") && (status.contains("w części") || status.contains("w czesci"))
    }

    pub fn is_experimental(&self) -> bool {
        self.experimental
    }

    fn permit_class(&self) -> PermitClass {
        if self.is_experimental() {
            PermitClass::Experimental
        } else {
            PermitClass::Regular
        }
    }

    /// Row identity independent of the source row number `Lp.`.
    fn dedupe_hash(&self) -> String {
        let mut map = self.raw.as_object().cloned().unwrap_or_default();
        map.retain(|key, _| !key.eq_ignore_ascii_case("lp."));
        sha256_hex(serde_json::to_vec(&map).unwrap_or_default())
    }
}

#[derive(Debug, Default)]
pub struct ParseReport {
    pub rows: Vec<PermitRow>,
    pub rows_read: usize,
    pub skipped_invalid: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PermitClass {
    Regular,
    Experimental,
}

#[derive(Debug, Clone)]
pub struct NetworkDraft {
    pub key: String,
    pub label: String,
    pub operator: Option<String>,
    pub scope: String,
    pub standard: String,
    pub is_experimental: bool,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct MultiplexDraft {
    pub key: String,
    pub network_key: String,
    pub block: String,
    pub frequency_hz: i64,
    pub bandwidth_hz: i32,
    pub region_label: Option<String>,
    pub official_ensemble_id: Option<i32>,
    pub official_network_id: Option<i32>,
    pub official_transport_stream_id: Option<i32>,
    pub status: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct SiteDraft {
    pub external_id: String,
    pub name: String,
    pub city: Option<String>,
    pub address: Option<String>,
    pub voivodeship: Option<String>,
    pub site_type: Option<String>,
    pub height_amsl_m: Option<f64>,
    pub latitude: f64,
    pub longitude: f64,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct TransmitterDraft {
    pub site_external_id: String,
    pub network_key: String,
    pub mux_key: String,
    pub block: String,
    pub decision_number: String,
    pub decision_date: Option<NaiveDate>,
    pub frequency_hz: i64,
    pub bandwidth_hz: i32,
    pub permit_status: String,
    pub is_experimental: bool,
    pub is_current: bool,
    pub erp_watts: Option<f64>,
    pub erp_dbw: Option<f64>,
    pub antenna_height_agl_m: Option<f64>,
    pub site_height_amsl_m: Option<f64>,
    pub polarization: Option<String>,
    pub antenna_type: Option<String>,
    pub antenna_configuration: Option<String>,
    pub radiation_pattern: Option<Vec<f64>>,
    pub system: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub row_hash: String,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct MergedSnapshot {
    pub as_of: NaiveDate,
    pub source_rows: usize,
    pub skipped_invalid: usize,
    pub networks: Vec<NetworkDraft>,
    pub multiplexes: Vec<MultiplexDraft>,
    pub sites: Vec<SiteDraft>,
    pub transmitters: Vec<TransmitterDraft>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UkeResource {
    pub id: String,
    pub created: String,
    pub file_url: String,
    pub data_date: Option<String>,
    pub file_size: Option<u64>,
}

// ---------------------------------------------------------------------------
// Discovery
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ResourcesEnvelope {
    #[serde(default)]
    data: Vec<ResourceEntry>,
}

#[derive(Debug, Deserialize)]
struct ResourceEntry {
    id: String,
    #[serde(default)]
    attributes: ResourceAttributes,
}

#[derive(Debug, Default, Deserialize)]
struct ResourceAttributes {
    created: Option<String>,
    title: Option<String>,
    format: Option<String>,
    file_url: Option<String>,
    data_date: Option<String>,
    file_size: Option<u64>,
}

/// Stable redacted cache key for the dataset resources listing.
pub fn resources_cache_key(profile: &BroadcastProfile) -> String {
    http_cache::redacted_key("uke_broadcast", &[profile.source_key, "resources"])
}

/// Stable redacted cache key for one discovered ZIP resource id.
pub fn resource_cache_key(profile: &BroadcastProfile, resource_id: &str) -> String {
    http_cache::redacted_key(
        "uke_broadcast",
        &[profile.source_key, "resource", resource_id],
    )
}

/// Selects the newest matching ZIP resource from the dane.gov.pl JSON:API
/// body.
///
/// The resources endpoint is not ordered by date, and it also carries a newer
/// CSV resource in some snapshots, so both the title and `format=zip` are
/// required before comparing `created`.
pub fn select_latest_resource(body: &[u8], profile: &BroadcastProfile) -> Result<UkeResource> {
    let envelope: ResourcesEnvelope =
        serde_json::from_slice(body).context("dane.gov.pl resources response is not valid JSON")?;

    let mut selected: Option<(DateTime<Utc>, u64, UkeResource)> = None;
    for entry in envelope.data {
        let attributes = entry.attributes;
        let Some(created) = attributes.created.as_deref() else {
            continue;
        };
        let Ok(created_at) = DateTime::parse_from_rfc3339(created) else {
            continue;
        };
        if !attributes
            .format
            .as_deref()
            .is_some_and(|format| format.eq_ignore_ascii_case("zip"))
        {
            continue;
        }
        if !attributes
            .title
            .as_deref()
            .is_some_and(|title| fold_text(title).contains(profile.title_prefix))
        {
            continue;
        }
        let Some(file_url) = attributes.file_url.filter(|url| !url.trim().is_empty()) else {
            continue;
        };
        let id_number = entry.id.parse::<u64>().unwrap_or(0);
        let candidate = UkeResource {
            id: entry.id,
            created: created.to_string(),
            file_url,
            data_date: attributes.data_date,
            file_size: attributes.file_size,
        };
        let created_at = created_at.with_timezone(&Utc);
        if selected
            .as_ref()
            .is_none_or(|(best_at, best_id, _)| (created_at, id_number) > (*best_at, *best_id))
        {
            selected = Some((created_at, id_number, candidate));
        }
    }

    selected.map(|(_, _, resource)| resource).ok_or_else(|| {
        anyhow!(
            "dane.gov.pl returned no matching {} ZIP resource",
            profile.dataset_label
        )
    })
}

// ---------------------------------------------------------------------------
// CSV parsing
// ---------------------------------------------------------------------------

struct Columns {
    status: usize,
    decision_number: usize,
    decision_date: usize,
    valid_from: usize,
    valid_to: usize,
    applicant: usize,
    mux_label: usize,
    block: usize,
    frequency: usize,
    bandwidth: usize,
    station_name: usize,
    location_text: usize,
    voivodeship: usize,
    antenna_type: usize,
    antenna_configuration: usize,
    longitude: usize,
    latitude: usize,
    site_height: usize,
    antenna_height: usize,
    polarization: usize,
    system: usize,
    erp_dbw: usize,
    erp_kw: usize,
    characteristic: usize,
    external_id: usize,
    directions: [usize; 36],
}

impl Columns {
    fn new(headers: &[String], profile: &BroadcastProfile) -> Result<Self> {
        let index = |name: &str| -> Result<usize> {
            headers
                .iter()
                .position(|header| header == name)
                .ok_or_else(|| {
                    anyhow!(
                        "{} CSV is missing the {name:?} column",
                        profile.dataset_label
                    )
                })
        };

        let mut directions = Vec::with_capacity(36);
        for step in 0..36 {
            directions.push(index(&format!("{}°", step * 10))?);
        }
        let directions: [usize; 36] = directions.try_into().map_err(|_| {
            anyhow!(
                "{} radiation-pattern columns are incomplete",
                profile.dataset_label
            )
        })?;

        Ok(Self {
            status: index("status")?,
            decision_number: index("numer pozwolenia/decyzji")?,
            decision_date: index("data pozwolenia/decyzji")?,
            valid_from: index("wazny od")?,
            valid_to: index("wazny do")?,
            applicant: index("wnioskodawca")?,
            mux_label: index("nazwa multipleksu")?,
            block: index("kanal/blok czestotliwosciowy")?,
            frequency: index("czestotliwosc srodkowa [mhz]")?,
            bandwidth: index("szerokosc kanalu [mhz]")?,
            station_name: index("nazwa stacji")?,
            location_text: index("lokalizacja stacji")?,
            voivodeship: index("wojewodztwo")?,
            antenna_type: index("typ anteny")?,
            antenna_configuration: index("konfiguracja systemu antenowego")?,
            longitude: index("dl.geogr. (wgs84)")?,
            latitude: index("sz.geogr. (wgs84)")?,
            site_height: index("wysokosc lokalizacji [m. npm]")?,
            antenna_height: index("wysokosc anteny [m. npt]")?,
            polarization: index("polaryzacja")?,
            system: index("system emisji")?,
            erp_dbw: index("erp[dbw]")?,
            erp_kw: index("erp[kw]")?,
            characteristic: index("charakterystyka")?,
            external_id: index("identyfikator")?,
            directions,
        })
    }
}

/// Parses one CP1250 UKE broadcast CSV (`_r` or `_h`).
///
/// Rows with missing or invalid coordinates are skipped and counted. A
/// revocation row is retained even without coordinates because it removes a
/// decision and never creates a transmitter.
pub fn parse_csv(bytes: &[u8], profile: &BroadcastProfile) -> Result<ParseReport> {
    let text = decode_cp1250(bytes, profile)?;
    let text = strip_legend_prefix(&text);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let raw_headers: Vec<String> = reader
        .headers()
        .with_context(|| format!("{} CSV has no header", profile.dataset_label))?
        .iter()
        .map(|header| header.replace('\u{feff}', "").trim().to_string())
        .collect();
    let normalized_headers: Vec<String> = raw_headers.iter().map(|h| normalize_header(h)).collect();
    let columns = Columns::new(&normalized_headers, profile)?;

    let mut report = ParseReport::default();
    for record in reader.records() {
        let record =
            record.with_context(|| format!("malformed {} CSV row", profile.dataset_label))?;
        if record.iter().all(|value| value.trim().is_empty()) {
            continue;
        }
        report.rows_read += 1;

        let text = |index: usize| record.get(index).map(str::trim).unwrap_or("");
        let status = required(text(columns.status), "Status", profile)?;
        let is_revocation = status.to_lowercase().contains("uchyl");
        let decision_number = required(
            text(columns.decision_number),
            "Numer pozwolenia/decyzji",
            profile,
        )?;
        let mux_label = required(text(columns.mux_label), "Nazwa multipleksu", profile)?;
        let block = required(text(columns.block), "Kanał/blok częstotliwościowy", profile)?;
        let external_id = required(text(columns.external_id), "identyfikator", profile)?;
        let decision_date =
            parse_optional_date(text(columns.decision_date)).context("invalid decision date")?;
        let valid_from =
            parse_optional_date(text(columns.valid_from)).context("invalid valid from")?;
        let valid_to = parse_optional_date(text(columns.valid_to)).context("invalid valid to")?;
        let coordinate = parse_coordinate(text(columns.latitude), text(columns.longitude));
        let raw = raw_row(&raw_headers, &record, profile);
        let experimental = profile.is_experimental(status, mux_label);

        // Revocations are decision events. They may be sparse: only the
        // identity columns and the decision/validity dates are required.
        // Everything else is parsed best-effort so a revocation can never
        // fail the whole snapshot on a missing transmitter parameter.
        if is_revocation {
            let frequency_hz = optional_decimal(text(columns.frequency))
                .ok()
                .flatten()
                .map(|mhz| (mhz * 1_000_000.0).round() as i64)
                .filter(|hz| *hz > 0)
                .unwrap_or(0);
            let bandwidth_hz = optional_decimal(text(columns.bandwidth))
                .ok()
                .flatten()
                .map(|mhz| (mhz * 1_000_000.0).round() as i32)
                .filter(|hz| *hz > 0)
                .unwrap_or(profile.default_bandwidth_hz);
            let (latitude, longitude) = match coordinate {
                Some((latitude, longitude)) => (Some(latitude), Some(longitude)),
                None => (None, None),
            };
            let system = profile
                .canonical_system(text(columns.system))
                .unwrap_or_else(|_| profile.default_system().to_string());
            report.rows.push(PermitRow {
                status: status.to_string(),
                experimental,
                decision_number: decision_number.to_string(),
                decision_date,
                valid_from,
                valid_to,
                applicant: optional(text(columns.applicant)),
                mux_label: mux_label.to_string(),
                block: block.to_string(),
                frequency_hz,
                bandwidth_hz,
                station_name: text(columns.station_name).to_string(),
                location_text: optional(text(columns.location_text)),
                voivodeship: normalize_voivodeship(text(columns.voivodeship)),
                antenna_type: optional(text(columns.antenna_type)),
                antenna_configuration: optional(text(columns.antenna_configuration)),
                latitude,
                longitude,
                site_height_amsl_m: optional_decimal(text(columns.site_height)).ok().flatten(),
                antenna_height_agl_m: optional_decimal(text(columns.antenna_height))
                    .ok()
                    .flatten(),
                polarization: optional(text(columns.polarization))
                    .map(|value| value.to_ascii_uppercase())
                    .filter(|value| value == "H" || value == "V"),
                system,
                erp_dbw: optional_decimal(text(columns.erp_dbw)).ok().flatten(),
                erp_watts: erp_watts(text(columns.erp_kw), text(columns.erp_dbw))
                    .ok()
                    .flatten(),
                characteristic: optional(text(columns.characteristic)),
                radiation_pattern: None,
                external_id: external_id.to_string(),
                raw,
            });
            continue;
        }

        let station_name = required(text(columns.station_name), "Nazwa stacji", profile)?;
        let system = required(text(columns.system), "System emisji", profile)?;
        let system = profile.canonical_system(system).with_context(|| {
            format!(
                "{} row {external_id}/{decision_number}",
                profile.dataset_label
            )
        })?;

        let frequency_mhz = parse_decimal(text(columns.frequency)).with_context(|| {
            format!(
                "{} row {external_id} has an invalid frequency",
                profile.dataset_label
            )
        })?;
        if frequency_mhz <= 0.0 {
            bail!(
                "{} row {external_id} has a non-positive frequency",
                profile.dataset_label
            );
        }
        let frequency_hz = (frequency_mhz * 1_000_000.0).round();
        if frequency_hz <= 0.0 {
            bail!(
                "{} row {external_id} has a non-positive frequency",
                profile.dataset_label
            );
        }
        let bandwidth_hz = if text(columns.bandwidth).is_empty() {
            profile.default_bandwidth_hz
        } else {
            let bandwidth_mhz = parse_decimal(text(columns.bandwidth)).with_context(|| {
                format!(
                    "{} row {external_id} has invalid bandwidth",
                    profile.dataset_label
                )
            })?;
            if bandwidth_mhz <= 0.0 {
                bail!(
                    "{} row {external_id} has non-positive bandwidth",
                    profile.dataset_label
                );
            }
            (bandwidth_mhz * 1_000_000.0).round() as i32
        };

        let Some((latitude, longitude)) = coordinate else {
            report.skipped_invalid += 1;
            tracing::warn!(
                external_id,
                decision_number,
                "skipping {} row with missing or invalid coordinates",
                profile.dataset_label
            );
            continue;
        };

        let radiation_pattern = parse_pattern(
            text(columns.characteristic),
            &columns.directions,
            &record,
            profile,
        )?;

        report.rows.push(PermitRow {
            status: status.to_string(),
            experimental,
            decision_number: decision_number.to_string(),
            decision_date,
            valid_from,
            valid_to,
            applicant: optional(text(columns.applicant)),
            mux_label: mux_label.to_string(),
            block: block.to_string(),
            frequency_hz: frequency_hz as i64,
            bandwidth_hz,
            station_name: station_name.to_string(),
            location_text: optional(text(columns.location_text)),
            voivodeship: normalize_voivodeship(text(columns.voivodeship)),
            antenna_type: optional(text(columns.antenna_type)),
            antenna_configuration: optional(text(columns.antenna_configuration)),
            latitude: Some(latitude),
            longitude: Some(longitude),
            site_height_amsl_m: optional_decimal(text(columns.site_height))
                .context("invalid site height")?,
            antenna_height_agl_m: optional_decimal(text(columns.antenna_height))
                .context("invalid antenna height")?,
            polarization: optional(text(columns.polarization))
                .map(|value| value.to_ascii_uppercase())
                .filter(|value| value == "H" || value == "V"),
            system,
            erp_dbw: optional_decimal(text(columns.erp_dbw)).context("invalid ERP[dBW]")?,
            erp_watts: erp_watts(text(columns.erp_kw), text(columns.erp_dbw))?,
            characteristic: optional(text(columns.characteristic)),
            radiation_pattern,
            external_id: external_id.to_string(),
            raw,
        });
    }

    Ok(report)
}

// ---------------------------------------------------------------------------
// Merge
// ---------------------------------------------------------------------------

type DecisionKey = (String, String, String, PermitClass, String);
type GroupKey = (String, String, String, PermitClass);

/// Merges parsed `_r` and `_h` rows into the current broadcast view.
pub fn merge_reports(
    reports: &[ParseReport],
    as_of: NaiveDate,
    profile: &BroadcastProfile,
) -> Result<MergedSnapshot> {
    let mut seen = BTreeSet::new();
    let mut unique: Vec<&PermitRow> = Vec::new();
    for report in reports {
        for row in &report.rows {
            if seen.insert(row.dedupe_hash()) {
                unique.push(row);
            }
        }
    }
    let skipped_invalid = reports.iter().map(|report| report.skipped_invalid).sum();
    if unique.is_empty() {
        bail!(
            "{} snapshot contains no parsable rows",
            profile.dataset_label
        );
    }
    let source_rows = unique.len();

    let revoked = revoked_decisions(&unique, profile);

    let mut groups: BTreeMap<GroupKey, Vec<&PermitRow>> = BTreeMap::new();
    for row in &unique {
        if row.is_revocation() {
            continue;
        }
        if revoked.contains(&decision_key(row)) {
            continue;
        }
        groups
            .entry((
                row.external_id.clone(),
                row.mux_label.clone(),
                row.block.clone(),
                row.permit_class(),
            ))
            .or_default()
            .push(row);
    }

    let mut selected: Vec<&PermitRow> = Vec::new();
    for rows in groups.values() {
        let active: Vec<&&PermitRow> = rows.iter().filter(|row| is_active(row, as_of)).collect();
        let candidates: Vec<&&PermitRow> = if active.is_empty() {
            rows.iter().collect()
        } else {
            active
        };
        let winner = candidates
            .into_iter()
            .max_by(|left, right| decision_key_sort(left).cmp(&decision_key_sort(right)))
            .expect("a non-empty group has a candidate");
        // A decision can have several validity versions in `_h` (an extension
        // keeps the decision number) and several antenna rows for the same
        // version. Keep only the winning validity window so a version change
        // is an update, not a second transmitter, while distinct antenna
        // configurations remain separate rows.
        for row in rows {
            if row.decision_number == winner.decision_number
                && row.valid_from == winner.valid_from
                && row.valid_to == winner.valid_to
            {
                selected.push(row);
            }
        }
    }

    let mut transmitter_map: BTreeMap<String, TransmitterDraft> = BTreeMap::new();
    for row in &selected {
        let draft = transmitter_draft(row, as_of, profile);
        transmitter_map.insert(draft.row_hash.clone(), draft);
    }
    let transmitters: Vec<TransmitterDraft> = transmitter_map.into_values().collect();
    if transmitters.is_empty() {
        bail!("{} snapshot selects no transmitters", profile.dataset_label);
    }

    let networks = build_networks(&transmitters, profile);
    let multiplexes = build_multiplexes(&transmitters, as_of, profile)?;
    let sites = build_sites(&transmitters, &selected, profile);

    Ok(MergedSnapshot {
        as_of,
        source_rows,
        skipped_invalid,
        networks,
        multiplexes,
        sites,
        transmitters,
    })
}

fn revoked_decisions(rows: &[&PermitRow], profile: &BroadcastProfile) -> BTreeSet<DecisionKey> {
    let mut revoked = BTreeSet::new();
    for revocation in rows.iter().filter(|row| row.is_revocation()) {
        if revocation.is_partial_revocation() {
            tracing::warn!(
                external_id = revocation.external_id,
                decision_number = revocation.decision_number,
                "{} partial revocation is not applied to the whole decision",
                profile.dataset_label
            );
            continue;
        }
        let revoked_at = revocation
            .decision_date
            .or(revocation.valid_from)
            .unwrap_or(NaiveDate::MIN);
        // The revocation status does not carry a target class. Match the exact
        // decision number across regular and experimental decisions first;
        // only fall back to a dated target when the source row is not explicit.
        let candidates: Vec<&PermitRow> = rows
            .iter()
            .copied()
            .filter(|row| {
                !row.is_revocation()
                    && row.external_id == revocation.external_id
                    && row.mux_label == revocation.mux_label
                    && row.block == revocation.block
                    && !revoked.contains(&decision_key(row))
            })
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let exact: Vec<&PermitRow> = candidates
            .iter()
            .copied()
            .filter(|row| row.decision_number == revocation.decision_number)
            .collect();
        if !exact.is_empty() {
            for row in exact {
                revoked.insert(decision_key(row));
            }
            continue;
        }

        let dated: Vec<&PermitRow> = candidates
            .iter()
            .copied()
            .filter(|row| row_date(row).is_none_or(|date| date <= revoked_at))
            .collect();
        let pool: Vec<&PermitRow> = if dated.is_empty() { candidates } else { dated };
        let same_class: Vec<&PermitRow> = pool
            .iter()
            .copied()
            .filter(|row| row.permit_class() == revocation.permit_class())
            .collect();
        let target = if same_class.is_empty() {
            pool.into_iter()
                .max_by(|left, right| decision_key_sort(left).cmp(&decision_key_sort(right)))
        } else {
            same_class
                .into_iter()
                .max_by(|left, right| decision_key_sort(left).cmp(&decision_key_sort(right)))
        };
        if let Some(target) = target {
            revoked.insert(decision_key(target));
        }
    }
    revoked
}

fn decision_key(row: &PermitRow) -> DecisionKey {
    (
        row.external_id.clone(),
        row.mux_label.clone(),
        row.block.clone(),
        row.permit_class(),
        row.decision_number.clone(),
    )
}

fn row_date(row: &PermitRow) -> Option<NaiveDate> {
    row.decision_date.or(row.valid_from)
}

fn decision_key_sort(row: &PermitRow) -> (Option<NaiveDate>, Option<NaiveDate>, &str) {
    (row.valid_from, row.decision_date, &row.decision_number)
}

fn is_active(row: &PermitRow, as_of: NaiveDate) -> bool {
    row.valid_from.is_none_or(|from| from <= as_of) && row.valid_to.is_none_or(|to| as_of <= to)
}

fn transmitter_draft(
    row: &PermitRow,
    as_of: NaiveDate,
    profile: &BroadcastProfile,
) -> TransmitterDraft {
    let network_key = profile.network_key(&row.mux_label);
    let mux_key = mux_key(&network_key, &row.block);
    let row_hash = transmitter_row_hash(row, &network_key);
    TransmitterDraft {
        site_external_id: row.external_id.clone(),
        network_key,
        mux_key,
        block: row.block.clone(),
        decision_number: row.decision_number.clone(),
        decision_date: row.decision_date,
        frequency_hz: row.frequency_hz,
        bandwidth_hz: row.bandwidth_hz,
        permit_status: row.status.clone(),
        is_experimental: row.is_experimental(),
        is_current: is_active(row, as_of),
        erp_watts: row.erp_watts,
        erp_dbw: row.erp_dbw,
        antenna_height_agl_m: row.antenna_height_agl_m,
        site_height_amsl_m: row.site_height_amsl_m,
        polarization: row.polarization.clone(),
        antenna_type: row.antenna_type.clone(),
        antenna_configuration: row.antenna_configuration.clone(),
        radiation_pattern: row.radiation_pattern.clone(),
        system: row.system.clone(),
        valid_from: row.valid_from,
        valid_to: row.valid_to,
        row_hash,
        raw: row.raw.clone(),
    }
}

fn transmitter_row_hash(row: &PermitRow, network_key: &str) -> String {
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%Y-%m-%d").to_string());
    // Every mutable source field participates in the canonical hash. Natural-
    // key changes (site/mux/decision/version/antenna configuration) create a
    // new row; changes here are updates that archive the previous state.
    let payload = json!([
        &row.external_id,
        network_key,
        &row.block,
        &row.decision_number,
        date(row.decision_date),
        row.frequency_hz,
        row.bandwidth_hz,
        &row.status,
        row.is_experimental(),
        row.erp_watts,
        row.erp_dbw,
        row.antenna_height_agl_m,
        row.site_height_amsl_m,
        &row.polarization,
        &row.antenna_type,
        &row.antenna_configuration,
        &row.radiation_pattern,
        &row.system,
        date(row.valid_from),
        date(row.valid_to),
    ]);
    sha256_hex(payload.to_string())
}

fn build_networks(
    transmitters: &[TransmitterDraft],
    profile: &BroadcastProfile,
) -> Vec<NetworkDraft> {
    let mut groups: BTreeMap<String, Vec<&TransmitterDraft>> = BTreeMap::new();
    for transmitter in transmitters {
        groups
            .entry(transmitter.network_key.clone())
            .or_default()
            .push(transmitter);
    }

    groups
        .into_iter()
        .map(|(key, rows)| {
            let label = rows[0].mux_label();
            let is_experimental =
                profile.is_experimental("", label) || rows.iter().all(|row| row.is_experimental);
            let scope = if is_experimental {
                "experimental"
            } else {
                profile.scope_for_key(&key)
            };
            let standard = dominant_standard(&rows, profile);
            let operator = rows
                .iter()
                .filter(|row| !row.is_experimental)
                .chain(rows.iter())
                .find_map(|row| row.raw.get("Wnioskodawca").and_then(Value::as_str))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            let raw = json!({
                "label": label,
                "source_rows": rows.len(),
                "_provenance": profile.provenance(),
            });
            NetworkDraft {
                key,
                label: label.to_string(),
                operator,
                scope: scope.to_string(),
                standard,
                is_experimental,
                raw,
            }
        })
        .collect()
}

/// The most common canonical system in a network decides its stored
/// `standard`; individual transmitters keep their own system.
fn dominant_standard(rows: &[&TransmitterDraft], profile: &BroadcastProfile) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.system.as_str()).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|(left_system, left_count), (right_system, right_count)| {
            left_count
                .cmp(right_count)
                .then_with(|| right_system.cmp(left_system))
        })
        .map(|(system, _)| profile.standard_for_system(system).to_string())
        .unwrap_or_else(|| {
            profile
                .standard_for_system(profile.default_system())
                .to_string()
        })
}

fn build_multiplexes(
    transmitters: &[TransmitterDraft],
    as_of: NaiveDate,
    profile: &BroadcastProfile,
) -> Result<Vec<MultiplexDraft>> {
    let mut groups: BTreeMap<String, Vec<&TransmitterDraft>> = BTreeMap::new();
    for transmitter in transmitters {
        groups
            .entry(transmitter.mux_key.clone())
            .or_default()
            .push(transmitter);
    }

    let network_scopes: HashMap<&str, &'static str> = transmitters
        .iter()
        .map(|row| {
            (
                row.network_key.as_str(),
                profile.scope_for_key(&row.network_key),
            )
        })
        .collect();

    groups
        .into_iter()
        .map(|(key, rows)| {
            let first = rows[0];
            for row in &rows {
                if row.frequency_hz != first.frequency_hz {
                    bail!(
                        "{} mux {key} has inconsistent frequencies {} and {}",
                        profile.dataset_label,
                        first.frequency_hz,
                        row.frequency_hz
                    );
                }
                if row.bandwidth_hz != first.bandwidth_hz {
                    bail!(
                        "{} mux {key} has inconsistent bandwidths",
                        profile.dataset_label
                    );
                }
            }
            let current: Vec<&&TransmitterDraft> =
                rows.iter().filter(|row| row.is_current).collect();
            let status = if current.iter().any(|row| !row.is_experimental) {
                "active"
            } else if current.iter().any(|row| row.is_experimental) {
                "experimental"
            } else if rows
                .iter()
                .any(|row| row.valid_from.is_some_and(|from| from > as_of))
            {
                "pending"
            } else {
                "expired"
            };
            let validity_rows: Vec<&&TransmitterDraft> = if current.is_empty() {
                rows.iter().collect()
            } else {
                current
            };
            let valid_from = validity_rows.iter().filter_map(|row| row.valid_from).min();
            let valid_to = validity_rows.iter().filter_map(|row| row.valid_to).max();
            let scope = network_scopes
                .get(first.network_key.as_str())
                .copied()
                .unwrap_or("local");
            let region_label = if scope == "national" {
                None
            } else {
                let mut regions: Vec<String> = rows
                    .iter()
                    .filter_map(|row| row.raw.get("Województwo").and_then(Value::as_str))
                    .filter_map(normalize_voivodeship)
                    .collect();
                regions.sort_unstable();
                regions.dedup();
                (!regions.is_empty()).then(|| regions.join(", "))
            };
            let raw = json!({
                "label": first.network_key,
                "block": first.block,
                "source_rows": rows.len(),
                "_provenance": profile.provenance(),
            });
            Ok(MultiplexDraft {
                key,
                network_key: first.network_key.clone(),
                block: first.block.clone(),
                frequency_hz: first.frequency_hz,
                bandwidth_hz: first.bandwidth_hz,
                region_label,
                official_ensemble_id: None,
                official_network_id: None,
                official_transport_stream_id: None,
                status: status.to_string(),
                valid_from,
                valid_to,
                raw,
            })
        })
        .collect()
}

fn build_sites(
    transmitters: &[TransmitterDraft],
    selected: &[&PermitRow],
    _profile: &BroadcastProfile,
) -> Vec<SiteDraft> {
    let mut rows_by_site: BTreeMap<String, Vec<&PermitRow>> = BTreeMap::new();
    for row in selected {
        rows_by_site
            .entry(row.external_id.clone())
            .or_default()
            .push(row);
    }
    let active_sites: BTreeSet<&str> = transmitters
        .iter()
        .filter(|row| row.is_current)
        .map(|row| row.site_external_id.as_str())
        .collect();

    rows_by_site
        .into_iter()
        .filter_map(|(external_id, rows)| {
            let preferred = rows
                .iter()
                .filter(|row| row.latitude.is_some() && row.longitude.is_some())
                .max_by(|left, right| {
                    let left_key = (
                        !left.is_experimental() && active_sites.contains(external_id.as_str()),
                        left.valid_from,
                        left.decision_date,
                    );
                    let right_key = (
                        !right.is_experimental() && active_sites.contains(external_id.as_str()),
                        right.valid_from,
                        right.decision_date,
                    );
                    left_key.cmp(&right_key)
                })?;
            let first = preferred;
            let name = first.station_name.clone();
            let site_type = site_type(&name);
            let raw = first.raw.clone();
            Some(SiteDraft {
                external_id,
                name: name.clone(),
                city: Some(name),
                address: first.location_text.clone(),
                voivodeship: first.voivodeship.clone(),
                site_type,
                height_amsl_m: first.site_height_amsl_m,
                latitude: first.latitude?,
                longitude: first.longitude?,
                raw,
            })
        })
        .collect()
}

fn site_type(name: &str) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    ["RTCN", "RTON", "SLR", "TSR"].into_iter().find_map(|kind| {
        (upper == kind || upper.starts_with(&format!("{kind} "))).then(|| kind.to_string())
    })
}

// ---------------------------------------------------------------------------
// ZIP
// ---------------------------------------------------------------------------

/// Parses the broadcast ZIP and returns the merged snapshot.
///
/// Missing `_r`/`_h` members or more than 5% invalid coordinate rows abort the
/// snapshot before any database write.
pub fn parse_zip(
    bytes: &[u8],
    as_of: NaiveDate,
    profile: &BroadcastProfile,
) -> Result<MergedSnapshot> {
    if bytes.len() as u64 > MAX_ZIP_BYTES {
        bail!("{} ZIP exceeds the size limit", profile.dataset_label);
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .with_context(|| format!("invalid {} ZIP archive", profile.dataset_label))?;
    let mut r_member: Option<(String, Vec<u8>)> = None;
    let mut h_member: Option<(String, Vec<u8>)> = None;
    let mut entries = Vec::new();
    let r_prefix = format!("{}_r_", profile.zip_prefix);
    let h_prefix = format!("{}_h_", profile.zip_prefix);

    for index in 0..archive.len() {
        let mut member = archive
            .by_index(index)
            .with_context(|| format!("invalid {} ZIP member {index}", profile.dataset_label))?;
        if member.is_dir() {
            continue;
        }
        let name = member
            .name()
            .with_context(|| format!("invalid {} ZIP member name {index}", profile.dataset_label))?
            .to_string();
        entries.push(name.clone());
        let base = name.rsplit('/').next().unwrap_or(&name);
        let lower = base.to_ascii_lowercase();
        let is_r = lower.starts_with(&r_prefix) && lower.ends_with(".csv");
        let is_h = lower.starts_with(&h_prefix) && lower.ends_with(".csv");
        if !is_r && !is_h {
            continue;
        }
        let bytes = read_member(&mut member, &name, profile)?;
        if is_r {
            if r_member.as_ref().is_none_or(|(current, _)| name > *current) {
                r_member = Some((name, bytes));
            }
        } else if h_member.as_ref().is_none_or(|(current, _)| name > *current) {
            h_member = Some((name, bytes));
        }
    }

    let mut missing = Vec::new();
    if r_member.is_none() {
        missing.push(format!("{r_prefix}*.csv"));
    }
    if h_member.is_none() {
        missing.push(format!("{h_prefix}*.csv"));
    }
    if !missing.is_empty() {
        bail!(
            "{} ZIP is missing required CSV(s): {}; entries: [{}]",
            profile.dataset_label,
            missing.join(", "),
            entries.join(", ")
        );
    }
    let r = parse_csv(&r_member.expect("checked").1, profile)?;
    let h = parse_csv(&h_member.expect("checked").1, profile)?;
    if r.rows_read == 0 || h.rows_read == 0 {
        bail!(
            "{} ZIP contains an empty {} CSV",
            profile.dataset_label,
            profile.zip_prefix
        );
    }
    let rows_read = r.rows_read + h.rows_read;
    let skipped_invalid = r.skipped_invalid + h.skipped_invalid;
    if rows_read > 0 && (skipped_invalid as f64) > (rows_read as f64 * 0.05) {
        bail!(
            "{} snapshot has {skipped_invalid}/{rows_read} invalid coordinate rows (over 5%)",
            profile.dataset_label
        );
    }

    merge_reports(&[r, h], as_of, profile)
}

fn read_member<R: Read + ?Sized>(
    member: &mut zip::read::ZipFile<'_, R>,
    name: &str,
    profile: &BroadcastProfile,
) -> Result<Vec<u8>> {
    if member.size() > MAX_CSV_BYTES {
        bail!(
            "{} ZIP member {name:?} exceeds the size limit",
            profile.dataset_label
        );
    }
    let mut bytes = Vec::with_capacity(member.size() as usize);
    member
        .by_ref()
        .take(MAX_CSV_BYTES + 1)
        .read_to_end(&mut bytes)
        .with_context(|| {
            format!(
                "could not read {} ZIP member {name:?}",
                profile.dataset_label
            )
        })?;
    if bytes.len() as u64 > MAX_CSV_BYTES {
        bail!(
            "{} ZIP member {name:?} exceeds the size limit",
            profile.dataset_label
        );
    }
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Row helpers
// ---------------------------------------------------------------------------

fn decode_cp1250(bytes: &[u8], profile: &BroadcastProfile) -> Result<String> {
    if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
        return Ok(text.into_owned());
    }
    let (text, _, had_errors) = WINDOWS_1250.decode(bytes);
    if had_errors {
        bail!("{} CSV is not valid CP1250", profile.dataset_label);
    }
    Ok(text.into_owned())
}

fn strip_legend_prefix(mut text: &str) -> &str {
    loop {
        let Some(newline) = text.find('\n') else {
            return text;
        };
        let first = text[..newline]
            .trim_start_matches('\u{feff}')
            .trim_start()
            .to_ascii_lowercase();
        if first.starts_with("pole;") {
            text = &text[newline + 1..];
        } else {
            return text;
        }
    }
}

fn normalize_header(raw: &str) -> String {
    fold_text(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fold_text(raw: &str) -> String {
    raw.trim_start_matches('\u{feff}')
        .chars()
        .map(fold_char)
        .collect::<String>()
        .to_lowercase()
}

fn fold_char(character: char) -> char {
    match character {
        'ą' | 'Ą' => 'a',
        'ć' | 'Ć' => 'c',
        'ę' | 'Ę' => 'e',
        'ł' | 'Ł' => 'l',
        'ń' | 'Ń' => 'n',
        'ó' | 'Ó' => 'o',
        'ś' | 'Ś' => 's',
        'ź' | 'Ź' => 'z',
        'ż' | 'Ż' => 'z',
        _ => character,
    }
}

fn required<'a>(value: &'a str, column: &str, profile: &BroadcastProfile) -> Result<&'a str> {
    if value.is_empty() {
        bail!(
            "{} CSV row has an empty {column} value",
            profile.dataset_label
        );
    }
    Ok(value)
}

fn optional(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Canonical lower-case names used by the public API filter. UKE publishes
/// uppercase names with mixed Polish/ASCII spellings (`ŚLĄSKIE`, `SLASKIE`),
/// so match the folded form and return the canonical spelling. Unknown values
/// are preserved as trimmed source text; they are never invented or dropped.
pub fn normalize_voivodeship(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let canonical = match fold_text(trimmed).as_str() {
        "dolnoslaskie" => "dolnośląskie",
        "kujawsko-pomorskie" => "kujawsko-pomorskie",
        "lubelskie" => "lubelskie",
        "lubuskie" => "lubuskie",
        "lodzkie" => "łódzkie",
        "malopolskie" => "małopolskie",
        "mazowieckie" => "mazowieckie",
        "opolskie" => "opolskie",
        "podkarpackie" => "podkarpackie",
        "podlaskie" => "podlaskie",
        "pomorskie" => "pomorskie",
        "slaskie" => "śląskie",
        "swietokrzyskie" => "świętokrzyskie",
        "warminsko-mazurskie" => "warmińsko-mazurskie",
        "wielkopolskie" => "wielkopolskie",
        "zachodniopomorskie" => "zachodniopomorskie",
        _ => return Some(trimmed.to_string()),
    };
    Some(canonical.to_string())
}

fn parse_decimal(value: &str) -> Result<f64> {
    let cleaned = value.trim().replace(['\u{a0}', ' '], "").replace(',', ".");
    let parsed: f64 = cleaned
        .parse()
        .with_context(|| format!("invalid decimal {value:?}"))?;
    if !parsed.is_finite() {
        bail!("non-finite decimal {value:?}");
    }
    Ok(parsed)
}

fn optional_decimal(value: &str) -> Result<Option<f64>> {
    if value.trim().is_empty() {
        Ok(None)
    } else {
        parse_decimal(value).map(Some)
    }
}

fn erp_watts(erp_kw: &str, erp_dbw: &str) -> Result<Option<f64>> {
    if !erp_kw.trim().is_empty() {
        let kw = parse_decimal(erp_kw)?;
        if kw < 0.0 {
            bail!("negative ERP[kW] {erp_kw:?}");
        }
        return Ok(Some(normalize_erp(kw * 1000.0)));
    }
    if !erp_dbw.trim().is_empty() {
        let dbw = parse_decimal(erp_dbw)?;
        return Ok(Some(normalize_erp(10f64.powf(dbw / 10.0))));
    }
    Ok(None)
}

/// Removes floating-point noise from decimal source ERP values so the numeric
/// column, the natural-key lookup and the row hash all see the same value
/// (`0,0151 kW` must be 15.1 W, not 15.100000000000001 W).
fn normalize_erp(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

fn parse_coordinate(latitude: &str, longitude: &str) -> Option<(f64, f64)> {
    if latitude.trim().is_empty() || longitude.trim().is_empty() {
        return None;
    }
    let coordinate = parse_coordinate_dms(latitude, longitude).ok()?;
    let (latitude, longitude) = (coordinate.lat(), coordinate.lon());
    ((MIN_LAT..=MAX_LAT).contains(&latitude) && (MIN_LON..=MAX_LON).contains(&longitude))
        .then_some((latitude, longitude))
}

fn parse_pattern(
    characteristic: &str,
    directions: &[usize; 36],
    record: &csv::StringRecord,
    profile: &BroadcastProfile,
) -> Result<Option<Vec<f64>>> {
    let characteristic = characteristic.trim();
    if characteristic.eq_ignore_ascii_case("ND") {
        return Ok(None);
    }
    let mut values = Vec::with_capacity(36);
    for index in directions {
        let value = record.get(*index).map(str::trim).unwrap_or("");
        values.push(if value.is_empty() {
            0.0
        } else {
            parse_decimal(value)?
        });
    }
    if characteristic.eq_ignore_ascii_case("D") {
        if values.len() != 36 {
            bail!(
                "{} directional pattern has {} values, expected 36",
                profile.dataset_label,
                values.len()
            );
        }
        Ok(Some(values))
    } else {
        bail!(
            "{} row has unknown antenna characteristic {characteristic:?}",
            profile.dataset_label
        );
    }
}

fn raw_row(headers: &[String], record: &csv::StringRecord, profile: &BroadcastProfile) -> Value {
    let mut map = Map::with_capacity(headers.len() + 1);
    for (index, header) in headers.iter().enumerate() {
        let value = record.get(index).map(str::trim).unwrap_or("");
        map.insert(
            header.clone(),
            if value.is_empty() {
                Value::Null
            } else {
                Value::String(value.to_string())
            },
        );
    }
    map.insert("_provenance".to_string(), profile.provenance());
    Value::Object(map)
}

fn mux_key(network_key: &str, block: &str) -> String {
    format!("{}:{}", network_key, slug(block))
}

fn slug(value: &str) -> String {
    let folded = fold_text(value);
    let mut slug = String::with_capacity(folded.len());
    let mut separator = false;
    for character in folded.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            separator = false;
            slug.push(character);
        } else {
            separator = true;
        }
    }
    slug
}

fn sha256_hex(value: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(value.as_ref()))
}

impl TransmitterDraft {
    fn mux_label(&self) -> &str {
        self.raw
            .get("Nazwa multipleksu")
            .and_then(Value::as_str)
            .unwrap_or(&self.network_key)
    }
}

// ---------------------------------------------------------------------------
// Database sync
// ---------------------------------------------------------------------------

/// History-relevant columns of the currently stored transmitter version.
#[derive(Debug, sqlx::FromRow)]
struct StoredTransmitterVersion {
    id: i64,
    row_hash: String,
    decision_number: String,
    decision_date: Option<NaiveDate>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    permit_status: String,
    erp_watts: Option<f64>,
    antenna_height_agl_m: Option<f64>,
    polarization: Option<String>,
    radiation_pattern: Option<Value>,
    raw: Value,
}

/// Upserts the merged snapshot. No row is deleted; transmitters missing from a
/// complete snapshot are retained with `is_current = false`.
pub async fn sync(
    pool: &PgPool,
    snapshot: &MergedSnapshot,
    run_start: DateTime<Utc>,
    profile: &BroadcastProfile,
) -> Result<RunStats> {
    if snapshot.source_rows == 0 {
        bail!("{} snapshot has no source rows", profile.dataset_label);
    }

    let mut tx = pool.begin().await?;
    let existing_current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_transmitters
         WHERE source_key = $1 AND is_current",
    )
    .bind(profile.source_key)
    .fetch_one(&mut *tx)
    .await?;
    let selected = snapshot.transmitters.len() as i64;
    if existing_current > 0 && selected * 2 < existing_current {
        bail!(
            "{} transmitter count dropped over 50% (selected {selected} vs {existing_current} current rows); aborting before writes",
            profile.dataset_label
        );
    }

    let mut network_ids: HashMap<&str, i64> = HashMap::new();
    for network in &snapshot.networks {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO broadcast_networks
                 (source_key, network_key, label, standard, operator, scope,
                  is_experimental, first_seen, last_seen, raw)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)
             ON CONFLICT (source_key, network_key) DO UPDATE SET
                 label = EXCLUDED.label,
                 standard = EXCLUDED.standard,
                 operator = EXCLUDED.operator,
                 scope = EXCLUDED.scope,
                 is_experimental = EXCLUDED.is_experimental,
                 last_seen = EXCLUDED.last_seen,
                 raw = EXCLUDED.raw
             RETURNING id",
        )
        .bind(profile.source_key)
        .bind(&network.key)
        .bind(&network.label)
        .bind(&network.standard)
        .bind(&network.operator)
        .bind(&network.scope)
        .bind(network.is_experimental)
        .bind(run_start)
        .bind(&network.raw)
        .fetch_one(&mut *tx)
        .await?;
        network_ids.insert(network.key.as_str(), id);
    }

    let mut multiplex_ids: HashMap<&str, i64> = HashMap::new();
    for multiplex in &snapshot.multiplexes {
        let network_id = *network_ids
            .get(multiplex.network_key.as_str())
            .ok_or_else(|| anyhow!("missing network {}", multiplex.network_key))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO broadcast_multiplexes
                 (network_id, source_key, mux_key, block_or_channel, frequency_hz,
                  bandwidth_hz, region_label, official_ensemble_id,
                  official_network_id, official_transport_stream_id, valid_from,
                  valid_to, status, first_seen, last_seen, raw)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                     $13, $14, $14, $15)
             ON CONFLICT (source_key, mux_key) DO UPDATE SET
                 network_id = EXCLUDED.network_id,
                 block_or_channel = EXCLUDED.block_or_channel,
                 frequency_hz = EXCLUDED.frequency_hz,
                 bandwidth_hz = EXCLUDED.bandwidth_hz,
                 region_label = EXCLUDED.region_label,
                 official_ensemble_id = EXCLUDED.official_ensemble_id,
                 official_network_id = EXCLUDED.official_network_id,
                 official_transport_stream_id = EXCLUDED.official_transport_stream_id,
                 valid_from = EXCLUDED.valid_from,
                 valid_to = EXCLUDED.valid_to,
                 status = EXCLUDED.status,
                 last_seen = EXCLUDED.last_seen,
                 raw = EXCLUDED.raw
             RETURNING id",
        )
        .bind(network_id)
        .bind(profile.source_key)
        .bind(&multiplex.key)
        .bind(&multiplex.block)
        .bind(multiplex.frequency_hz)
        .bind(multiplex.bandwidth_hz)
        .bind(&multiplex.region_label)
        .bind(multiplex.official_ensemble_id)
        .bind(multiplex.official_network_id)
        .bind(multiplex.official_transport_stream_id)
        .bind(multiplex.valid_from)
        .bind(multiplex.valid_to)
        .bind(&multiplex.status)
        .bind(run_start)
        .bind(&multiplex.raw)
        .fetch_one(&mut *tx)
        .await?;
        multiplex_ids.insert(multiplex.key.as_str(), id);
    }

    let mut site_ids: HashMap<&str, i64> = HashMap::new();
    for site in &snapshot.sites {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO broadcast_sites
                 (source_key, external_id, name, location, voivodeship, city,
                  address, site_type, height_amsl_m, first_seen, last_seen, raw)
             VALUES ($1, $2, $3,
                     ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                     $6, $7, $8, $9, $10, $11, $11, $12)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 location = EXCLUDED.location,
                 voivodeship = EXCLUDED.voivodeship,
                 city = EXCLUDED.city,
                 address = EXCLUDED.address,
                 site_type = EXCLUDED.site_type,
                 height_amsl_m = EXCLUDED.height_amsl_m,
                 last_seen = EXCLUDED.last_seen,
                 raw = EXCLUDED.raw
             RETURNING id",
        )
        .bind(profile.source_key)
        .bind(&site.external_id)
        .bind(&site.name)
        .bind(site.longitude)
        .bind(site.latitude)
        .bind(&site.voivodeship)
        .bind(&site.city)
        .bind(&site.address)
        .bind(&site.site_type)
        .bind(site.height_amsl_m)
        .bind(run_start)
        .bind(&site.raw)
        .fetch_one(&mut *tx)
        .await?;
        site_ids.insert(site.external_id.as_str(), id);
    }

    let mut all_hashes = Vec::with_capacity(snapshot.transmitters.len());
    let mut changed = 0i64;
    for transmitter in &snapshot.transmitters {
        all_hashes.push(transmitter.row_hash.clone());
        let multiplex_id = *multiplex_ids
            .get(transmitter.mux_key.as_str())
            .ok_or_else(|| anyhow!("missing multiplex {}", transmitter.mux_key))?;
        let site_id = *site_ids
            .get(transmitter.site_external_id.as_str())
            .ok_or_else(|| anyhow!("missing site {}", transmitter.site_external_id))?;

        let existing_row: Option<StoredTransmitterVersion> = sqlx::query_as(
            "SELECT id, row_hash, decision_number, decision_date, valid_from,
                    valid_to, permit_status, erp_watts::float8 AS erp_watts,
                    antenna_height_agl_m::float8 AS antenna_height_agl_m,
                    polarization, radiation_pattern, raw
             FROM broadcast_transmitters
             WHERE source_key = $1 AND site_id = $2 AND multiplex_id = $3
               AND decision_number = $4
               AND decision_date IS NOT DISTINCT FROM $5
               AND antenna_configuration IS NOT DISTINCT FROM $6
               AND is_experimental = $7
             ORDER BY id LIMIT 1",
        )
        .bind(profile.source_key)
        .bind(site_id)
        .bind(multiplex_id)
        .bind(&transmitter.decision_number)
        .bind(transmitter.decision_date)
        .bind(&transmitter.antenna_configuration)
        .bind(transmitter.is_experimental)
        .fetch_optional(&mut *tx)
        .await?;

        match existing_row {
            Some(existing) if existing.row_hash == transmitter.row_hash => {
                update_transmitter(&mut tx, existing.id, multiplex_id, site_id, transmitter)
                    .await?;
            }
            Some(existing) => {
                let conflict: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM broadcast_transmitters
                     WHERE source_key = $1 AND row_hash = $2 AND id <> $3",
                )
                .bind(profile.source_key)
                .bind(&transmitter.row_hash)
                .bind(existing.id)
                .fetch_optional(&mut *tx)
                .await?;
                if let Some(other) = conflict {
                    insert_history(&mut tx, existing.id, &existing, run_start).await?;
                    update_transmitter(&mut tx, other, multiplex_id, site_id, transmitter).await?;
                    sqlx::query(
                        "UPDATE broadcast_transmitters
                         SET is_current = false, last_seen = $2 WHERE id = $1",
                    )
                    .bind(existing.id)
                    .bind(run_start)
                    .execute(&mut *tx)
                    .await?;
                } else {
                    // Archive the superseded state before replacing the
                    // current row. The old row hash belongs to history; the
                    // new hash belongs to the live transmitter.
                    insert_history(&mut tx, existing.id, &existing, run_start).await?;
                    update_transmitter_with_hash(
                        &mut tx,
                        existing.id,
                        multiplex_id,
                        site_id,
                        transmitter,
                    )
                    .await?;
                }
                changed += 1;
            }
            None => {
                insert_transmitter(&mut tx, multiplex_id, site_id, transmitter, profile).await?;
                changed += 1;
            }
        }
    }

    // A complete snapshot retires rows that are no longer selected without
    // deleting them. Incomplete snapshots were rejected above.
    sqlx::query(
        "UPDATE broadcast_transmitters
         SET is_current = false
         WHERE source_key = $1 AND NOT (row_hash::text = ANY($2::text[]))",
    )
    .bind(profile.source_key)
    .bind(&all_hashes)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    tracing::info!(
        source_rows = snapshot.source_rows,
        networks = snapshot.networks.len(),
        multiplexes = snapshot.multiplexes.len(),
        sites = snapshot.sites.len(),
        transmitters = snapshot.transmitters.len(),
        changed,
        "{} snapshot upserted",
        profile.dataset_label
    );
    Ok(RunStats {
        seen: snapshot.source_rows as i64,
        changed,
        skipped: false,
    })
}

async fn insert_transmitter(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    multiplex_id: i64,
    site_id: i64,
    transmitter: &TransmitterDraft,
    profile: &BroadcastProfile,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, decision_date,
              permit_status, is_experimental, is_current, erp_watts, erp_dbw,
              antenna_height_agl_m, site_height_amsl_m, polarization, antenna_type,
              antenna_configuration, radiation_pattern, system, valid_from,
              valid_to, row_hash, first_seen, last_seen, raw)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                 $14, $15, $16, $17, $18, $19, $20, now(), now(), $21)
         ON CONFLICT (source_key, row_hash) DO UPDATE SET
             multiplex_id = EXCLUDED.multiplex_id,
             site_id = EXCLUDED.site_id,
             decision_number = EXCLUDED.decision_number,
             decision_date = EXCLUDED.decision_date,
             permit_status = EXCLUDED.permit_status,
             is_experimental = EXCLUDED.is_experimental,
             is_current = EXCLUDED.is_current,
             erp_watts = EXCLUDED.erp_watts,
             erp_dbw = EXCLUDED.erp_dbw,
             antenna_height_agl_m = EXCLUDED.antenna_height_agl_m,
             site_height_amsl_m = EXCLUDED.site_height_amsl_m,
             polarization = EXCLUDED.polarization,
             antenna_type = EXCLUDED.antenna_type,
             antenna_configuration = EXCLUDED.antenna_configuration,
             radiation_pattern = EXCLUDED.radiation_pattern,
             system = EXCLUDED.system,
             valid_from = EXCLUDED.valid_from,
             valid_to = EXCLUDED.valid_to,
             last_seen = now(),
             raw = EXCLUDED.raw",
    )
    .bind(multiplex_id)
    .bind(site_id)
    .bind(profile.source_key)
    .bind(&transmitter.decision_number)
    .bind(transmitter.decision_date)
    .bind(&transmitter.permit_status)
    .bind(transmitter.is_experimental)
    .bind(transmitter.is_current)
    .bind(transmitter.erp_watts)
    .bind(transmitter.erp_dbw)
    .bind(transmitter.antenna_height_agl_m)
    .bind(transmitter.site_height_amsl_m)
    .bind(&transmitter.polarization)
    .bind(&transmitter.antenna_type)
    .bind(&transmitter.antenna_configuration)
    .bind(radiation_pattern(transmitter))
    .bind(&transmitter.system)
    .bind(transmitter.valid_from)
    .bind(transmitter.valid_to)
    .bind(&transmitter.row_hash)
    .bind(&transmitter.raw)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn update_transmitter(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: i64,
    multiplex_id: i64,
    site_id: i64,
    transmitter: &TransmitterDraft,
) -> Result<()> {
    sqlx::query(
        "UPDATE broadcast_transmitters SET
             multiplex_id = $2, site_id = $3, decision_number = $4,
             decision_date = $5, permit_status = $6, is_experimental = $7,
             is_current = $8, erp_watts = $9, erp_dbw = $10,
             antenna_height_agl_m = $11, site_height_amsl_m = $12,
             polarization = $13, antenna_type = $14, antenna_configuration = $15,
             radiation_pattern = $16, system = $17, valid_from = $18,
             valid_to = $19, last_seen = now(), raw = $20
         WHERE id = $1",
    )
    .bind(id)
    .bind(multiplex_id)
    .bind(site_id)
    .bind(&transmitter.decision_number)
    .bind(transmitter.decision_date)
    .bind(&transmitter.permit_status)
    .bind(transmitter.is_experimental)
    .bind(transmitter.is_current)
    .bind(transmitter.erp_watts)
    .bind(transmitter.erp_dbw)
    .bind(transmitter.antenna_height_agl_m)
    .bind(transmitter.site_height_amsl_m)
    .bind(&transmitter.polarization)
    .bind(&transmitter.antenna_type)
    .bind(&transmitter.antenna_configuration)
    .bind(radiation_pattern(transmitter))
    .bind(&transmitter.system)
    .bind(transmitter.valid_from)
    .bind(transmitter.valid_to)
    .bind(&transmitter.raw)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn update_transmitter_with_hash(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: i64,
    multiplex_id: i64,
    site_id: i64,
    transmitter: &TransmitterDraft,
) -> Result<()> {
    sqlx::query(
        "UPDATE broadcast_transmitters SET
             multiplex_id = $2, site_id = $3, decision_number = $4,
             decision_date = $5, permit_status = $6, is_experimental = $7,
             is_current = $8, erp_watts = $9, erp_dbw = $10,
             antenna_height_agl_m = $11, site_height_amsl_m = $12,
             polarization = $13, antenna_type = $14, antenna_configuration = $15,
             radiation_pattern = $16, system = $17, valid_from = $18,
             valid_to = $19, row_hash = $20, last_seen = now(), raw = $21
         WHERE id = $1",
    )
    .bind(id)
    .bind(multiplex_id)
    .bind(site_id)
    .bind(&transmitter.decision_number)
    .bind(transmitter.decision_date)
    .bind(&transmitter.permit_status)
    .bind(transmitter.is_experimental)
    .bind(transmitter.is_current)
    .bind(transmitter.erp_watts)
    .bind(transmitter.erp_dbw)
    .bind(transmitter.antenna_height_agl_m)
    .bind(transmitter.site_height_amsl_m)
    .bind(&transmitter.polarization)
    .bind(&transmitter.antenna_type)
    .bind(&transmitter.antenna_configuration)
    .bind(radiation_pattern(transmitter))
    .bind(&transmitter.system)
    .bind(transmitter.valid_from)
    .bind(transmitter.valid_to)
    .bind(&transmitter.row_hash)
    .bind(&transmitter.raw)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_history(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    transmitter_id: i64,
    version: &StoredTransmitterVersion,
    observed_at: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO broadcast_transmitter_history
             (transmitter_id, observed_at, decision_number, decision_date,
              valid_from, valid_to, permit_status, erp_watts,
              antenna_height_agl_m, polarization, radiation_pattern, row_hash, raw)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (transmitter_id, row_hash) DO NOTHING",
    )
    .bind(transmitter_id)
    .bind(observed_at)
    .bind(&version.decision_number)
    .bind(version.decision_date)
    .bind(version.valid_from)
    .bind(version.valid_to)
    .bind(&version.permit_status)
    .bind(version.erp_watts)
    .bind(version.antenna_height_agl_m)
    .bind(&version.polarization)
    .bind(version.radiation_pattern.clone())
    .bind(&version.row_hash)
    .bind(&version.raw)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn radiation_pattern(transmitter: &TransmitterDraft) -> Option<Value> {
    transmitter
        .radiation_pattern
        .as_ref()
        .map(|pattern| json!(pattern))
}

// ---------------------------------------------------------------------------
// Worker run
// ---------------------------------------------------------------------------

/// Discovers the latest ZIP, parses it and syncs the broadcast tables.
pub async fn run(
    pool: &PgPool,
    policy: &SourcePolicy,
    profile: &BroadcastProfile,
) -> Result<Option<RunStats>> {
    run_at(pool, policy, Utc::now(), profile).await
}

/// Testable worker entry point with an injected clock. Production calls
/// [`run`]; tests pin the snapshot/validity and budget timestamps here.
pub async fn run_at(
    pool: &PgPool,
    policy: &SourcePolicy,
    now: DateTime<Utc>,
    profile: &BroadcastProfile,
) -> Result<Option<RunStats>> {
    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(profile.resources_url)
        .to_string();
    if !http_cache::reserve_run_budget(pool, profile.source_key, now).await? {
        tracing::info!(
            source = profile.source_key,
            "broadcast source budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(profile.user_agent)
        .build()?;

    let processed = async {
        let Some(listing) = fetch_resources(pool, &client, &endpoint, &cap, now, profile).await?
        else {
            return Ok(RunStats::default());
        };
        let resource = listing.resource.clone();
        let zip_key = resource_cache_key(profile, &resource.id);
        let zip = match fetch_zip(
            pool,
            &client,
            &resource.file_url,
            &zip_key,
            &cap,
            now,
            profile,
        )
        .await
        {
            Ok(zip) => zip,
            Err(error) => {
                let _ =
                    http_cache::invalidate_request(pool, profile.source_key, &listing.request_key)
                        .await;
                return Err(error);
            }
        };
        let Some(zip) = zip else {
            fetch_runtime::record_success(
                pool,
                profile.source_key,
                &listing.request_key,
                now,
                listing.etag.as_deref(),
                listing.last_modified.as_deref(),
                &listing.sha256,
            )
            .await?;
            return Ok(RunStats::default());
        };
        let processed = async {
            let snapshot = parse_zip(&zip.bytes, now.date_naive(), profile)?;
            sync(pool, &snapshot, now, profile).await
        }
        .await;
        let stats = match processed {
            Ok(stats) => stats,
            Err(error) => {
                let message = format!(
                    "{} snapshot processing failed: {}",
                    profile.dataset_label,
                    http_cache::without_url_message(&error)
                );
                record_broadcast_error(
                    pool,
                    profile,
                    &zip_key,
                    now,
                    fetch_runtime::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                let _ =
                    http_cache::invalidate_request(pool, profile.source_key, &listing.request_key)
                        .await;
                return Err(error);
            }
        };
        fetch_runtime::record_success(
            pool,
            profile.source_key,
            &zip_key,
            now,
            zip.etag.as_deref(),
            zip.last_modified.as_deref(),
            &sha256_hex(&zip.bytes),
        )
        .await?;
        fetch_runtime::record_success(
            pool,
            profile.source_key,
            &listing.request_key,
            now,
            listing.etag.as_deref(),
            listing.last_modified.as_deref(),
            &listing.sha256,
        )
        .await?;
        cleanup_old_resource_keys(pool, profile, &zip_key).await?;
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        tracing::warn!(%error, "{} import failed", profile.dataset_label);
    }

    processed.map(Some)
}

async fn record_broadcast_error(
    pool: &PgPool,
    profile: &BroadcastProfile,
    request_key: &str,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    if let Err(error) = http_cache::record_error(
        pool,
        profile.source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await
    {
        tracing::error!(%error, source = profile.source_key, request_key, "broadcast cache error write failed");
    }
}

async fn cleanup_old_resource_keys(
    pool: &PgPool,
    profile: &BroadcastProfile,
    current_key: &str,
) -> Result<()> {
    let prefix = format!("uke_broadcast:{}:resource:", profile.source_key);
    sqlx::query(
        "DELETE FROM fetch_cache
         WHERE source_key = $1
           AND left(request_key, length($2)) = $2
           AND request_key <> $3",
    )
    .bind(profile.source_key)
    .bind(prefix)
    .bind(current_key)
    .execute(pool)
    .await?;
    Ok(())
}

struct FetchedListing {
    resource: UkeResource,
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
}

async fn fetch_resources(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    cap: &http_cache::RequestCap,
    now: DateTime<Utc>,
    profile: &BroadcastProfile,
) -> Result<Option<FetchedListing>> {
    let request_key = resources_cache_key(profile);
    if http_cache::cache_backoff_active(pool, profile.source_key, &request_key, now).await? {
        tracing::info!(
            source = profile.source_key,
            "resources listing is in cache backoff; skipping"
        );
        return Ok(None);
    }
    http_cache::acquire_request_slot(cap, pool, profile.source_key, &request_key, now).await?;
    let conditional =
        fetch_runtime::conditional_headers(pool, profile.source_key, &request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, profile.user_agent),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!(
                "{} resources request failed: {}",
                profile.dataset_label,
                error.without_url()
            );
            record_broadcast_error(
                pool,
                profile,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, profile.source_key, &request_key, now).await?;
        return Ok(None);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let next = http_cache::retry_after_at(response.headers(), now, 60);
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        let message = format!("{} resources HTTP {status}", profile.dataset_label);
        record_broadcast_error(
            pool,
            profile,
            &request_key,
            now,
            error_status,
            &message,
            Some(next),
        )
        .await;
        bail!(
            "{} resources rate limited or unavailable: HTTP {status}",
            profile.dataset_label
        );
    }
    if !status.is_success() {
        let message = format!(
            "{} resources fetch failed: HTTP {status}",
            profile.dataset_label
        );
        record_broadcast_error(
            pool,
            profile,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("{} resources HTTP {status}", profile.dataset_label),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    let bytes = match read_body(response, profile).await {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = format!(
                "{} resources body read failed: {}",
                profile.dataset_label,
                http_cache::without_url_message(&error)
            );
            record_broadcast_error(
                pool,
                profile,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(error);
        }
    };
    let resource = match select_latest_resource(&bytes, profile) {
        Ok(resource) => resource,
        Err(error) => {
            let message = format!(
                "{} resources rejected: {}",
                profile.dataset_label,
                http_cache::without_url_message(&error)
            );
            record_broadcast_error(
                pool,
                profile,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    let sha256 = sha256_hex(&bytes);
    Ok(Some(FetchedListing {
        resource,
        request_key,
        etag,
        last_modified,
        sha256,
    }))
}

struct FetchedZip {
    bytes: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
}

async fn fetch_zip(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    cap: &http_cache::RequestCap,
    now: DateTime<Utc>,
    profile: &BroadcastProfile,
) -> Result<Option<FetchedZip>> {
    if http_cache::cache_backoff_active(pool, profile.source_key, request_key, now).await? {
        tracing::info!(
            source = profile.source_key,
            "broadcast ZIP is in cache backoff; skipping"
        );
        bail!("{} ZIP is in cache backoff", profile.dataset_label);
    }
    http_cache::acquire_request_slot(cap, pool, profile.source_key, request_key, now).await?;
    let conditional =
        fetch_runtime::conditional_headers(pool, profile.source_key, request_key).await?;
    let previous_hash =
        http_cache::cached_content_sha256(pool, profile.source_key, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, profile.user_agent),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!(
                "{} ZIP request failed: {}",
                profile.dataset_label,
                error.without_url()
            );
            record_broadcast_error(
                pool,
                profile,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, profile.source_key, request_key, now).await?;
        return Ok(None);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let next = http_cache::retry_after_at(response.headers(), now, 60);
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        let message = format!("{} ZIP HTTP {status}", profile.dataset_label);
        record_broadcast_error(
            pool,
            profile,
            request_key,
            now,
            error_status,
            &message,
            Some(next),
        )
        .await;
        bail!(
            "{} ZIP rate limited or unavailable: HTTP {status}",
            profile.dataset_label
        );
    }
    if !status.is_success() {
        record_broadcast_error(
            pool,
            profile,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("{} ZIP HTTP {status}", profile.dataset_label),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{} ZIP fetch failed: HTTP {status}", profile.dataset_label);
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    let bytes = match read_body(response, profile).await {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = format!(
                "{} ZIP body read failed: {}",
                profile.dataset_label,
                http_cache::without_url_message(&error)
            );
            record_broadcast_error(
                pool,
                profile,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(error);
        }
    };
    let sha256 = sha256_hex(&bytes);
    if previous_hash.as_deref() == Some(sha256.as_str()) {
        fetch_runtime::record_success(
            pool,
            profile.source_key,
            request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        return Ok(None);
    }
    Ok(Some(FetchedZip {
        bytes,
        etag,
        last_modified,
    }))
}

async fn read_body(response: reqwest::Response, profile: &BroadcastProfile) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ZIP_BYTES)
    {
        bail!("{} response exceeds the size limit", profile.dataset_label);
    }
    let bytes = response.bytes().await.map_err(|error| {
        anyhow!(
            "{} body read failed: {}",
            profile.dataset_label,
            error.without_url()
        )
    })?;
    if bytes.len() as u64 > MAX_ZIP_BYTES {
        bail!("{} response exceeds the size limit", profile.dataset_label);
    }
    Ok(bytes.to_vec())
}
