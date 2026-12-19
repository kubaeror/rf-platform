//! NOAA Space Weather Prediction Center (SWPC) products for Phase C9a.
//!
//! One worker polls a fixed NOAA SWPC product map. Each product has its own due
//! time (fast 300 s, medium 900 s, slow 3600 s, daily 86400 s) backed by
//! `space_weather_feed_state`; conditional GET state lives in `fetch_cache`.
//! A run reserves one fetch-budget unit and may fetch several products.
//!
//! Failure policy:
//! * `304 Not Modified` is a healthy skip and never writes observations.
//! * `404`/schema/range failures fail only that product; the last good rows and
//!   grid stay in place and the product gets a slow per-product retry.
//! * `429`/`5xx` back off the whole source through `fetch_cache` and
//!   `fetch_budget`.
//!
//! NOAA SWPC is public domain. The adapter never writes the regulatory
//! `stations`/`network_sites` tables.
//!
//! Units are normalised at the boundary: Kp is unitless, wind is km/s and
//! cm^-3, IMF is nT, X-ray flux is W/m^2, proton flux is pfu, F10.7 is sfu,
//! Dst is nT, and D-RAP is the Highest Affected Frequency in MHz for 1 dB
//! vertical absorption (not an absorption value in dB).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use reqwest::header::{ETAG, LAST_MODIFIED, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "NOAA_SWPC";
pub const DEFAULT_ENDPOINT: &str = "https://services.swpc.noaa.gov/";
pub const ATTRIBUTION: &str =
    "Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.";
pub const USER_AGENT_VALUE: &str = "rf-platform-noaa-swpc/0.1";
pub const POLAND_BBOX: (f64, f64, f64, f64) = (49.0, 14.0, 55.0, 24.0);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const PERMANENT_RETRY_SECS: i64 = 1_800;
const SERVER_BACKOFF_SECS: i64 = 480;
const BATCH_SIZE: usize = 500;

pub const P_KP_3H: &str = "kp_3h";
pub const P_KP_1M: &str = "kp_1m";
pub const P_KP_FORECAST: &str = "kp_forecast";
pub const P_SCALES: &str = "scales";
pub const P_ALERTS: &str = "alerts";
pub const P_SOLAR_WIND_SPEED: &str = "solar_wind_speed";
pub const P_SOLAR_WIND_DENSITY: &str = "solar_wind_density";
pub const P_IMF_BT: &str = "imf_bt";
pub const P_IMF_BZ_GSM: &str = "imf_bz_gsm";
pub const P_XRAY_FLUX: &str = "xray_flux";
pub const P_XRAY_FLARE: &str = "xray_flare";
pub const P_PROTON_FLUX: &str = "proton_flux";
pub const P_F107: &str = "f107";
pub const P_SOLAR_CYCLE_SSN: &str = "solar_cycle_ssn";
pub const P_SOLAR_CYCLE_SSN_SMOOTHED: &str = "solar_cycle_ssn_smoothed";
pub const P_SOLAR_CYCLE_F107: &str = "solar_cycle_f107";
pub const P_DST: &str = "dst";
pub const P_DRAP_HAF_MAX: &str = "drap_haf_max";
pub const P_DRAP_HAF_MEAN: &str = "drap_haf_mean";
pub const P_DRAP_HAF_GRID: &str = "drap_haf_1db";

/// One product's cadence group. The group interval is both the due time and
/// the `space_weather_feed_state.expected_interval_secs`; staleness is three
/// missed intervals, as recommended by the C9 research report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductGroup {
    Fast,
    Medium,
    Slow,
    Daily,
}

impl ProductGroup {
    pub const fn expected_interval_secs(self) -> i32 {
        match self {
            Self::Fast => 300,
            Self::Medium => 900,
            Self::Slow => 3_600,
            Self::Daily => 86_400,
        }
    }

    pub const fn stale_after_secs(self) -> i32 {
        self.expected_interval_secs() * 3
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Medium => "medium",
            Self::Slow => "slow",
            Self::Daily => "daily",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductKind {
    Kp3h,
    Kp1m,
    KpForecast,
    Scales,
    Alerts,
    WindSummary,
    MagSummary,
    F107Summary,
    XrayLatest,
    DrapHaf,
    Xray1d,
    Proton1d,
    Wind1m,
    Mag1m,
    F107Daily,
    SolarCycle,
    Dst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductSpec {
    pub name: &'static str,
    pub path: &'static str,
    pub group: ProductGroup,
    pub kind: ProductKind,
}

const fn product(
    name: &'static str,
    path: &'static str,
    group: ProductGroup,
    kind: ProductKind,
) -> ProductSpec {
    ProductSpec {
        name,
        path,
        group,
        kind,
    }
}

/// The complete NOAA SWPC product map. Order is the fetch order within a run;
/// fast products come first so a slow product cannot delay the dashboard.
pub const PRODUCTS: [ProductSpec; 17] = [
    product(
        "kp_1m",
        "/json/planetary_k_index_1m.json",
        ProductGroup::Fast,
        ProductKind::Kp1m,
    ),
    product(
        "scales",
        "/products/noaa-scales.json",
        ProductGroup::Fast,
        ProductKind::Scales,
    ),
    product(
        "alerts",
        "/products/alerts.json",
        ProductGroup::Fast,
        ProductKind::Alerts,
    ),
    product(
        "solar_wind_speed_summary",
        "/products/summary/solar-wind-speed.json",
        ProductGroup::Fast,
        ProductKind::WindSummary,
    ),
    product(
        "solar_wind_mag_summary",
        "/products/summary/solar-wind-mag-field.json",
        ProductGroup::Fast,
        ProductKind::MagSummary,
    ),
    product(
        "f107_summary",
        "/products/summary/10cm-flux.json",
        ProductGroup::Fast,
        ProductKind::F107Summary,
    ),
    product(
        "xray_latest",
        "/json/goes/primary/xray-flares-latest.json",
        ProductGroup::Fast,
        ProductKind::XrayLatest,
    ),
    product(
        "drap_haf",
        "/text/drap_global_frequencies.txt",
        ProductGroup::Fast,
        ProductKind::DrapHaf,
    ),
    product(
        "kp_3h",
        "/products/noaa-planetary-k-index.json",
        ProductGroup::Medium,
        ProductKind::Kp3h,
    ),
    product(
        "kp_forecast",
        "/products/noaa-planetary-k-index-forecast.json",
        ProductGroup::Medium,
        ProductKind::KpForecast,
    ),
    product(
        "xray_1d",
        "/json/goes/primary/xrays-1-day.json",
        ProductGroup::Medium,
        ProductKind::Xray1d,
    ),
    product(
        "proton_1d",
        "/json/goes/primary/integral-protons-1-day.json",
        ProductGroup::Medium,
        ProductKind::Proton1d,
    ),
    product(
        "solar_wind_1m",
        "/json/rtsw/rtsw_wind_1m.json",
        ProductGroup::Slow,
        ProductKind::Wind1m,
    ),
    product(
        "solar_wind_mag_1m",
        "/json/rtsw/rtsw_mag_1m.json",
        ProductGroup::Slow,
        ProductKind::Mag1m,
    ),
    product(
        "f107_30d",
        "/products/10cm-flux-30-day.json",
        ProductGroup::Daily,
        ProductKind::F107Daily,
    ),
    product(
        "solar_cycle",
        "/json/solar-cycle/observed-solar-cycle-indices.json",
        ProductGroup::Daily,
        ProductKind::SolarCycle,
    ),
    product(
        "dst",
        "/products/kyoto-dst.json",
        ProductGroup::Daily,
        ProductKind::Dst,
    ),
];

/// One scalar observation ready for `space_weather_observations`.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub product: &'static str,
    pub component: String,
    pub valid_at: DateTime<Utc>,
    pub value: f64,
    pub unit: &'static str,
    pub quality: &'static str,
    pub issued_at: Option<DateTime<Utc>>,
    pub raw: Value,
}

/// One R/S/G scale row ready for `space_weather_scales`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScaleRow {
    pub valid_on: NaiveDate,
    pub issued_at: Option<DateTime<Utc>>,
    pub lead_day: i16,
    pub r_scale: Option<i16>,
    pub r_text: Option<String>,
    pub r_minor_prob: Option<f64>,
    pub r_major_prob: Option<f64>,
    pub s_scale: Option<i16>,
    pub s_text: Option<String>,
    pub s_prob: Option<f64>,
    pub g_scale: Option<i16>,
    pub g_text: Option<String>,
}

/// One issued alert ready for `space_weather_alerts`.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertRow {
    pub product_id: String,
    pub issue_datetime: DateTime<Utc>,
    pub message_code: Option<String>,
    pub serial_number: Option<String>,
    pub message: String,
}

/// A parsed numeric D-RAP HAF grid. Row 0 is 89N, row 89 is 89S;
/// longitude runs -178..178 in 4-degree steps.
#[derive(Debug, Clone, PartialEq)]
pub struct DrapGrid {
    pub valid_at: DateTime<Utc>,
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
    pub lat_step: f64,
    pub lon_step: f64,
    pub rows: usize,
    pub cols: usize,
    pub grid_order: &'static str,
    pub values: Vec<f32>,
    pub bbox_max: Option<f64>,
    pub bbox_mean: Option<f64>,
    pub xray_message: Option<String>,
    pub proton_message: Option<String>,
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn json_value(body: &[u8], product: &str) -> Result<Value> {
    serde_json::from_slice(body)
        .with_context(|| format!("NOAA SWPC {product} schema change: response is not valid JSON"))
}

fn json_array<'a>(value: &'a Value, product: &str) -> Result<&'a [Value]> {
    let rows = value.as_array().ok_or_else(|| {
        anyhow!("NOAA SWPC {product} schema change: response is not a JSON array")
    })?;
    if rows.is_empty() {
        bail!("NOAA SWPC {product} schema change: empty JSON array");
    }
    Ok(rows)
}

fn single_json_object(body: &[u8], product: &str) -> Result<Value> {
    let value = json_value(body, product)?;
    match &value {
        Value::Object(_) => Ok(value),
        Value::Array(rows) if !rows.is_empty() => Ok(rows[0].clone()),
        Value::Array(_) => bail!("NOAA SWPC {product} schema change: empty JSON array"),
        _ => bail!("NOAA SWPC {product} schema change: expected a JSON object"),
    }
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    let value = object.get(key)?;
    if let Some(number) = value.as_f64() {
        return number.is_finite().then_some(number);
    }
    let parsed = value.as_str()?.trim().parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn bounded(value: Option<f64>, min: f64, max: f64) -> Option<f64> {
    value.filter(|value| (min..=max).contains(value))
}

fn parse_utc(raw: &str) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(value) = DateTime::parse_from_rfc3339(raw) {
        return Some(value.with_timezone(&Utc));
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %H:%M UTC",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(value.and_utc());
        }
    }
    None
}

fn time_field(object: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    object.get(key).and_then(Value::as_str).and_then(parse_utc)
}

#[allow(clippy::too_many_arguments)]
fn observation(
    product: &'static str,
    component: impl Into<String>,
    valid_at: DateTime<Utc>,
    value: f64,
    unit: &'static str,
    quality: &'static str,
    issued_at: Option<DateTime<Utc>>,
    raw: &Value,
) -> Observation {
    Observation {
        product,
        component: component.into(),
        valid_at,
        value,
        unit,
        quality,
        issued_at,
        raw: raw.clone(),
    }
}

fn require_observations(rows: Vec<Observation>, product: &str) -> Result<Vec<Observation>> {
    if rows.is_empty() {
        bail!("NOAA SWPC {product} schema change: no valid observations");
    }
    Ok(rows)
}

fn require_rows<T>(rows: Vec<T>, product: &str) -> Result<Vec<T>> {
    if rows.is_empty() {
        bail!("NOAA SWPC {product} schema change: no valid rows");
    }
    Ok(rows)
}

fn sorted(mut rows: Vec<Observation>) -> Vec<Observation> {
    rows.sort_by(|left, right| {
        left.valid_at
            .cmp(&right.valid_at)
            .then_with(|| left.product.cmp(right.product))
            .then_with(|| left.component.cmp(&right.component))
    });
    rows
}

// ---------------------------------------------------------------------------
// Parsers
// ---------------------------------------------------------------------------

pub fn parse_kp_3h(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_KP_3H)?;
    let rows = json_array(&value, P_KP_3H)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(kp) = bounded(number(object, "Kp"), 0.0, 9.0) else {
            continue;
        };
        observations.push(observation(
            P_KP_3H, "", valid_at, kp, "unitless", "observed", None, row,
        ));
    }
    require_observations(sorted(observations), P_KP_3H)
}

pub fn parse_kp_1m(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_KP_1M)?;
    let rows = json_array(&value, P_KP_1M)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(kp) = bounded(number(object, "estimated_kp"), 0.0, 9.0) else {
            continue;
        };
        observations.push(observation(
            P_KP_1M,
            "",
            valid_at,
            kp,
            "unitless",
            "estimated",
            None,
            row,
        ));
    }
    require_observations(sorted(observations), P_KP_1M)
}

pub fn parse_kp_forecast(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_KP_FORECAST)?;
    let rows = json_array(&value, P_KP_FORECAST)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(kp) = bounded(number(object, "kp"), 0.0, 9.0) else {
            continue;
        };
        let quality = match text(object, "observed") {
            Some("observed") => "observed",
            Some("estimated") => "estimated",
            Some("predicted") => "predicted",
            _ => continue,
        };
        observations.push(observation(
            P_KP_FORECAST,
            "",
            valid_at,
            kp,
            "unitless",
            quality,
            None,
            row,
        ));
    }
    require_observations(sorted(observations), P_KP_FORECAST)
}

fn scale_value(object: Option<&Map<String, Value>>) -> Result<(Option<i16>, Option<String>)> {
    let Some(object) = object else {
        return Ok((None, None));
    };
    let scale = match number(object, "Scale") {
        Some(value) if (0.0..=5.0).contains(&value) => Some(value as i16),
        Some(_) => bail!("NOAA SWPC scales schema change: scale outside 0..5"),
        None => None,
    };
    let text = text(object, "Text").map(str::to_string);
    Ok((scale, text))
}

fn probability(object: Option<&Map<String, Value>>, key: &str) -> Option<f64> {
    object
        .and_then(|object| number(object, key))
        .filter(|value| (0.0..=100.0).contains(value))
}

pub fn parse_scales(body: &[u8]) -> Result<Vec<ScaleRow>> {
    let value = json_value(body, P_SCALES)?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("NOAA SWPC scales schema change: expected a JSON object"))?;
    let mut rows = Vec::new();
    for (key, value) in object {
        let Ok(lead_day) = key.parse::<i16>() else {
            continue;
        };
        if !(-1..=3).contains(&lead_day) {
            continue;
        }
        let Some(row) = value.as_object() else {
            continue;
        };
        let Some(date) = text(row, "DateStamp")
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
        else {
            continue;
        };
        let issued_at = text(row, "TimeStamp")
            .and_then(|value| NaiveTime::parse_from_str(value, "%H:%M:%S").ok())
            .map(|time| NaiveDateTime::new(date, time).and_utc());

        let (r_scale, r_text) = scale_value(row.get("R").and_then(Value::as_object))?;
        let (s_scale, s_text) = scale_value(row.get("S").and_then(Value::as_object))?;
        let (g_scale, g_text) = scale_value(row.get("G").and_then(Value::as_object))?;

        rows.push(ScaleRow {
            valid_on: date,
            issued_at,
            lead_day,
            r_scale,
            r_text,
            r_minor_prob: probability(row.get("R").and_then(Value::as_object), "MinorProb"),
            r_major_prob: probability(row.get("R").and_then(Value::as_object), "MajorProb"),
            s_scale,
            s_text,
            s_prob: probability(row.get("S").and_then(Value::as_object), "Prob"),
            g_scale,
            g_text,
        });
    }
    rows.sort_by_key(|row| row.lead_day);
    require_rows(rows, P_SCALES)
}

fn message_header(message: &str, prefix: &str) -> Option<String> {
    message.lines().find_map(|line| {
        line.trim()
            .strip_prefix(prefix)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

pub fn parse_alerts(body: &[u8]) -> Result<Vec<AlertRow>> {
    let value = json_value(body, P_ALERTS)?;
    let rows = json_array(&value, P_ALERTS)?;
    let mut alerts = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(product_id) = text(object, "product_id") else {
            continue;
        };
        let Some(issue_datetime) = time_field(object, "issue_datetime") else {
            continue;
        };
        let Some(message) = text(object, "message") else {
            continue;
        };
        alerts.push(AlertRow {
            product_id: product_id.to_string(),
            issue_datetime,
            message_code: message_header(message, "Space Weather Message Code:"),
            serial_number: message_header(message, "Serial Number:"),
            message: message.to_string(),
        });
    }
    alerts.sort_by_key(|alert| alert.issue_datetime);
    require_rows(alerts, P_ALERTS)
}

fn wind_quality(object: &Map<String, Value>) -> &'static str {
    if number(object, "overall_quality") == Some(0.0) {
        "observed"
    } else {
        "preliminary"
    }
}

pub fn parse_wind_1m(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_SOLAR_WIND_SPEED)?;
    let rows = json_array(&value, P_SOLAR_WIND_SPEED)?;
    let mut observations = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(object) = object(row) else { continue };
        if object.get("active").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let quality = wind_quality(object);
        if let Some(speed) = bounded(number(object, "proton_speed"), 0.0, 3_000.0) {
            observations.push(observation(
                P_SOLAR_WIND_SPEED,
                "",
                valid_at,
                speed,
                "km/s",
                quality,
                None,
                row,
            ));
        }
        if let Some(density) = bounded(number(object, "proton_density"), 0.0, 1_000.0) {
            observations.push(observation(
                P_SOLAR_WIND_DENSITY,
                "",
                valid_at,
                density,
                "cm^-3",
                quality,
                None,
                row,
            ));
        }
    }
    require_observations(sorted(observations), P_SOLAR_WIND_SPEED)
}

pub fn parse_mag_1m(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_IMF_BT)?;
    let rows = json_array(&value, P_IMF_BT)?;
    let mut observations = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(object) = object(row) else { continue };
        if object.get("active").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let quality = wind_quality(object);
        if let Some(bt) = bounded(number(object, "bt"), -200.0, 200.0) {
            observations.push(observation(
                P_IMF_BT, "", valid_at, bt, "nT", quality, None, row,
            ));
        }
        if let Some(bz) = bounded(number(object, "bz_gsm"), -200.0, 200.0) {
            observations.push(observation(
                P_IMF_BZ_GSM,
                "",
                valid_at,
                bz,
                "nT",
                quality,
                None,
                row,
            ));
        }
    }
    require_observations(sorted(observations), P_IMF_BT)
}

pub fn parse_xrays_1d(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_XRAY_FLUX)?;
    let rows = json_array(&value, P_XRAY_FLUX)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(energy) = text(object, "energy") else {
            continue;
        };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(flux) = number(object, "flux").filter(|value| *value > 0.0) else {
            continue;
        };
        observations.push(observation(
            P_XRAY_FLUX,
            energy,
            valid_at,
            flux,
            "W/m^2",
            "observed",
            None,
            row,
        ));
    }
    require_observations(sorted(observations), P_XRAY_FLUX)
}

pub fn parse_protons_1d(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_PROTON_FLUX)?;
    let rows = json_array(&value, P_PROTON_FLUX)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(energy) = text(object, "energy") else {
            continue;
        };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(flux) = number(object, "flux").filter(|value| *value >= 0.0) else {
            continue;
        };
        observations.push(observation(
            P_PROTON_FLUX,
            energy,
            valid_at,
            flux,
            "pfu",
            "observed",
            None,
            row,
        ));
    }
    require_observations(sorted(observations), P_PROTON_FLUX)
}

pub fn parse_f107_30d(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_F107)?;
    let rows = json_array(&value, P_F107)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(flux) = number(object, "flux").filter(|value| *value > 0.0) else {
            continue;
        };
        observations.push(observation(
            P_F107, "2800MHz", valid_at, flux, "sfu", "observed", None, row,
        ));
    }
    require_observations(sorted(observations), P_F107)
}

pub fn parse_f107_summary(body: &[u8]) -> Result<Vec<Observation>> {
    let value = single_json_object(body, P_F107)?;
    let Some(object) = value.as_object() else {
        bail!("NOAA SWPC f107 summary schema change: expected an object");
    };
    let Some(valid_at) = time_field(object, "time_tag") else {
        bail!("NOAA SWPC f107 summary schema change: missing time_tag");
    };
    let Some(flux) = number(object, "flux").filter(|value| *value > 0.0) else {
        bail!("NOAA SWPC f107 summary schema change: missing positive flux");
    };
    Ok(vec![observation(
        P_F107, "2800MHz", valid_at, flux, "sfu", "observed", None, &value,
    )])
}

pub fn parse_wind_summary(body: &[u8]) -> Result<Vec<Observation>> {
    let value = single_json_object(body, P_SOLAR_WIND_SPEED)?;
    let Some(object) = value.as_object() else {
        bail!("NOAA SWPC wind summary schema change: expected an object");
    };
    let Some(valid_at) = time_field(object, "time_tag") else {
        bail!("NOAA SWPC wind summary schema change: missing time_tag");
    };
    let Some(speed) = bounded(number(object, "proton_speed"), 0.0, 3_000.0) else {
        bail!("NOAA SWPC wind summary schema change: missing proton_speed");
    };
    Ok(vec![observation(
        P_SOLAR_WIND_SPEED,
        "",
        valid_at,
        speed,
        "km/s",
        "observed",
        None,
        &value,
    )])
}

pub fn parse_mag_summary(body: &[u8]) -> Result<Vec<Observation>> {
    let value = single_json_object(body, P_IMF_BT)?;
    let Some(object) = value.as_object() else {
        bail!("NOAA SWPC mag summary schema change: expected an object");
    };
    let Some(valid_at) = time_field(object, "time_tag") else {
        bail!("NOAA SWPC mag summary schema change: missing time_tag");
    };
    let mut observations = Vec::with_capacity(2);
    if let Some(bt) = bounded(number(object, "bt"), -200.0, 200.0) {
        observations.push(observation(
            P_IMF_BT, "", valid_at, bt, "nT", "observed", None, &value,
        ));
    }
    if let Some(bz) = bounded(number(object, "bz_gsm"), -200.0, 200.0) {
        observations.push(observation(
            P_IMF_BZ_GSM,
            "",
            valid_at,
            bz,
            "nT",
            "observed",
            None,
            &value,
        ));
    }
    require_observations(observations, P_IMF_BT)
}

pub fn parse_xray_latest(body: &[u8]) -> Result<Vec<Observation>> {
    let value = single_json_object(body, P_XRAY_FLUX)?;
    let Some(object) = value.as_object() else {
        bail!("NOAA SWPC xray latest schema change: expected an object");
    };
    let Some(updated_at) = time_field(object, "time_tag") else {
        bail!("NOAA SWPC xray latest schema change: missing time_tag");
    };
    let mut observations = Vec::with_capacity(2);
    if let Some(flux) = number(object, "current_int_xrlong").filter(|value| *value > 0.0) {
        observations.push(observation(
            P_XRAY_FLUX,
            "0.1-0.8nm",
            updated_at,
            flux,
            "W/m^2",
            "observed",
            None,
            &value,
        ));
    }
    if let (Some(max_time), Some(max_flux)) = (
        time_field(object, "max_time"),
        number(object, "max_xrlong").filter(|value| *value > 0.0),
    ) {
        observations.push(observation(
            P_XRAY_FLARE,
            "0.1-0.8nm",
            max_time,
            max_flux,
            "W/m^2",
            "observed",
            Some(updated_at),
            &value,
        ));
    }
    require_observations(observations, P_XRAY_FLUX)
}

fn month_start(raw: &str) -> Option<DateTime<Utc>> {
    let (year, month) = raw.trim().split_once('-')?;
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    let date = NaiveDate::from_ymd_opt(year, month, 1)?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc())
}

pub fn parse_solar_cycle(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_SOLAR_CYCLE_SSN)?;
    let rows = json_array(&value, P_SOLAR_CYCLE_SSN)?;
    let mut observations = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = text(object, "time-tag").and_then(month_start) else {
            continue;
        };
        if let Some(ssn) = bounded(number(object, "ssn"), 0.0, 1_000.0) {
            observations.push(observation(
                P_SOLAR_CYCLE_SSN,
                "monthly",
                valid_at,
                ssn,
                "count",
                "observed",
                None,
                row,
            ));
        }
        if let Some(ssn) = bounded(number(object, "smoothed_ssn"), 0.0, 1_000.0) {
            observations.push(observation(
                P_SOLAR_CYCLE_SSN_SMOOTHED,
                "monthly",
                valid_at,
                ssn,
                "count",
                "observed",
                None,
                row,
            ));
        }
        if let Some(flux) = number(object, "f10.7").filter(|value| *value > 0.0) {
            observations.push(observation(
                P_SOLAR_CYCLE_F107,
                "monthly",
                valid_at,
                flux,
                "sfu",
                "observed",
                None,
                row,
            ));
        }
    }
    require_observations(sorted(observations), P_SOLAR_CYCLE_SSN)
}

pub fn parse_dst(body: &[u8]) -> Result<Vec<Observation>> {
    let value = json_value(body, P_DST)?;
    let rows = json_array(&value, P_DST)?;
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = object(row) else { continue };
        let Some(valid_at) = time_field(object, "time_tag") else {
            continue;
        };
        let Some(dst) = bounded(number(object, "dst"), -2_000.0, 2_000.0) else {
            continue;
        };
        observations.push(observation(
            P_DST, "", valid_at, dst, "nT", "observed", None, row,
        ));
    }
    require_observations(sorted(observations), P_DST)
}

fn header_value(line: &str, prefix: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(prefix)?;
    let (_, value) = rest.split_once(':')?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Parses the fixed-width D-RAP HAF text product. Any header, column, row,
/// length, or range change rejects the whole grid: a partial grid is never
/// written.
pub fn parse_drap_haf(text: &str) -> Result<DrapGrid> {
    let mut valid_at = None;
    let mut xray_message = None;
    let mut proton_message = None;
    let mut expect_columns = false;
    let mut columns_seen = false;
    let mut in_table = false;
    let mut row_lats: Vec<f64> = Vec::with_capacity(90);
    let mut values: Vec<f32> = Vec::with_capacity(90 * 90);

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(value) = header_value(trimmed, "# Product Valid At") {
            valid_at = parse_utc(&value);
            continue;
        }
        if let Some(value) = header_value(trimmed, "#  X-RAY Message") {
            xray_message = Some(value);
            continue;
        }
        if let Some(value) = header_value(trimmed, "#  Proton Message") {
            proton_message = Some(value);
            continue;
        }
        if trimmed.contains("Frequency (MHz)") {
            expect_columns = true;
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        if expect_columns {
            if trimmed.chars().all(|character| character == '-') {
                bail!("NOAA SWPC D-RAP schema change: missing longitude header");
            }
            let mut columns = Vec::with_capacity(90);
            for token in trimmed.split_whitespace() {
                let Ok(value) = token.parse::<f64>() else {
                    bail!("NOAA SWPC D-RAP schema change: invalid longitude header");
                };
                columns.push(value);
            }
            if columns.len() != 90 {
                bail!(
                    "NOAA SWPC D-RAP schema change: {} longitude columns",
                    columns.len()
                );
            }
            for (index, value) in columns.iter().enumerate() {
                let expected = -178.0 + index as f64 * 4.0;
                if *value != expected {
                    bail!("NOAA SWPC D-RAP schema change: longitude {value} at column {index}");
                }
            }
            expect_columns = false;
            columns_seen = true;
            continue;
        }
        if trimmed.chars().all(|character| character == '-') {
            in_table = true;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((latitude, row_values)) = trimmed.split_once('|') else {
            bail!("NOAA SWPC D-RAP schema change: malformed grid row");
        };
        let Ok(latitude) = latitude.trim().parse::<f64>() else {
            bail!("NOAA SWPC D-RAP schema change: invalid grid latitude");
        };
        let mut row = Vec::with_capacity(90);
        for token in row_values.split_whitespace() {
            let value = token
                .parse::<f32>()
                .map_err(|_| anyhow!("NOAA SWPC D-RAP schema change: invalid HAF value"))?;
            if !value.is_finite() || !(0.0..=100.0).contains(&value) {
                bail!("NOAA SWPC D-RAP schema change: HAF value {value} outside 0..100 MHz");
            }
            row.push(value);
        }
        if row.len() != 90 {
            bail!(
                "NOAA SWPC D-RAP schema change: row {latitude} has {} columns",
                row.len()
            );
        }
        row_lats.push(latitude);
        values.extend(row);
    }

    let Some(valid_at) = valid_at else {
        bail!("NOAA SWPC D-RAP schema change: missing Product Valid At");
    };
    if !columns_seen {
        bail!("NOAA SWPC D-RAP schema change: missing longitude header");
    }
    if row_lats.len() != 90 || values.len() != 8_100 {
        bail!(
            "NOAA SWPC D-RAP schema change: {} rows and {} values",
            row_lats.len(),
            values.len()
        );
    }
    for (index, latitude) in row_lats.iter().enumerate() {
        let expected = 89.0 - index as f64 * 2.0;
        if *latitude != expected {
            bail!("NOAA SWPC D-RAP schema change: latitude {latitude} at row {index}");
        }
    }

    let mut grid = DrapGrid {
        valid_at,
        lat_min: -89.0,
        lat_max: 89.0,
        lon_min: -178.0,
        lon_max: 178.0,
        lat_step: 2.0,
        lon_step: 4.0,
        rows: 90,
        cols: 90,
        grid_order: "lat_desc_lon_asc",
        values,
        bbox_max: None,
        bbox_mean: None,
        xray_message,
        proton_message,
    };
    let (bbox_max, bbox_mean) = poland_bbox_summary(&grid);
    grid.bbox_max = bbox_max;
    grid.bbox_mean = bbox_mean;
    Ok(grid)
}

/// The Poland bbox summary uses the grid's own lat/lon metadata and includes
/// every cell whose centre is inside `49..55N, 14..24E`.
pub fn poland_bbox_summary(grid: &DrapGrid) -> (Option<f64>, Option<f64>) {
    let (min_lat, min_lon, max_lat, max_lon) = POLAND_BBOX;
    let mut count = 0usize;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0f64;
    for row in 0..grid.rows {
        let lat = grid.lat_max - row as f64 * grid.lat_step;
        if !(min_lat..=max_lat).contains(&lat) {
            continue;
        }
        for column in 0..grid.cols {
            let lon = grid.lon_min + column as f64 * grid.lon_step;
            if !(min_lon..=max_lon).contains(&lon) {
                continue;
            }
            let value = f64::from(grid.values[row * grid.cols + column]);
            count += 1;
            max = max.max(value);
            sum += value;
        }
    }
    if count == 0 {
        (None, None)
    } else {
        // Round the ingest summary to 1e-6 MHz so the real[] input does not
        // leak f32 representation noise into the API contract.
        let mean = sum / count as f64;
        (
            Some((max * 1_000_000.0).round() / 1_000_000.0),
            Some((mean * 1_000_000.0).round() / 1_000_000.0),
        )
    }
}

// ---------------------------------------------------------------------------
// Due-time gating
// ---------------------------------------------------------------------------

/// A product is due when its normal cadence has elapsed since the last
/// *success* (NULL means it has never succeeded) and no `fetch_cache` backoff
/// is active. While a product has a recorded error, the cache backoff alone
/// governs the retry, so a failed daily product retries after 8/30 minutes
/// instead of waiting another whole day.
pub fn is_due(
    last_success_at: Option<DateTime<Utc>>,
    retrying: bool,
    next_allowed_at: Option<DateTime<Utc>>,
    interval_secs: i32,
    now: DateTime<Utc>,
) -> bool {
    let cadence_elapsed = retrying
        || last_success_at.is_none_or(|last| {
            now.signed_duration_since(last) >= chrono::Duration::seconds(i64::from(interval_secs))
        });
    let backoff_elapsed = next_allowed_at.is_none_or(|next| next <= now);
    cadence_elapsed && backoff_elapsed
}

async fn cache_next_allowed(pool: &PgPool, url: &str) -> Result<Option<DateTime<Utc>>> {
    let value: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(SOURCE)
    .bind(url)
    .fetch_optional(pool)
    .await?;
    Ok(value.flatten())
}

async fn due_products(
    pool: &PgPool,
    _base_url: &str,
    now: DateTime<Utc>,
) -> Result<Vec<&'static ProductSpec>> {
    #[derive(sqlx::FromRow)]
    struct FeedRow {
        product: String,
        last_success_at: Option<DateTime<Utc>>,
        last_error: Option<String>,
    }

    let feed_rows: Vec<FeedRow> = sqlx::query_as(
        "SELECT product, last_success_at, last_error FROM space_weather_feed_state
         WHERE source_key = $1",
    )
    .bind(SOURCE)
    .fetch_all(pool)
    .await?;
    let feed_state: HashMap<String, (Option<DateTime<Utc>>, bool)> = feed_rows
        .into_iter()
        .map(|row| (row.product, (row.last_success_at, row.last_error.is_some())))
        .collect();

    let cache_rows: Vec<(String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, next_allowed_at FROM fetch_cache WHERE source_key = $1",
    )
    .bind(SOURCE)
    .fetch_all(pool)
    .await?;
    let next_allowed: HashMap<String, Option<DateTime<Utc>>> = cache_rows.into_iter().collect();

    Ok(PRODUCTS
        .iter()
        .filter(|spec| {
            let (last_success_at, retrying) =
                feed_state.get(spec.name).copied().unwrap_or((None, false));
            is_due(
                last_success_at,
                retrying,
                next_allowed.get(&cache_key(spec)).copied().flatten(),
                spec.group.expected_interval_secs(),
                now,
            )
        })
        .collect())
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

struct FetchedBody {
    body: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
}

/// A source-level backoff (429 or exhausted 5xx). The run loop must stop
/// requesting further products instead of walking into the same throttled
/// upstream.
#[derive(Debug)]
struct SourceBackoff {
    message: String,
}

impl std::fmt::Display for SourceBackoff {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SourceBackoff {}

fn source_backoff(message: String) -> anyhow::Error {
    anyhow::Error::new(SourceBackoff { message })
}

fn cache_key(spec: &ProductSpec) -> String {
    http_cache::redacted_key("noaa_swpc", &[spec.name])
}

fn product_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn header_string(
    response: &reqwest::Response,
    header: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

async fn read_body(response: reqwest::Response) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        bail!("NOAA SWPC response exceeds the 8 MiB limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("NOAA SWPC body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("NOAA SWPC response exceeds the 8 MiB limit");
    }
    Ok(bytes.to_vec())
}

async fn record_permanent_error(
    pool: &PgPool,
    request_key: &str,
    now: DateTime<Utc>,
    message: &str,
) -> Result<()> {
    fetch_runtime::record_error(
        pool,
        SOURCE,
        request_key,
        now,
        fetch_runtime::ErrorStatus::Error,
        message,
        None,
    )
    .await?;
    // Keep the slow retry on the product only. Passing `next_allowed_at` to
    // `record_error` would also move the whole-source budget clock; a 404 in a
    // daily product must not block fast products.
    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = $3
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(SOURCE)
    .bind(request_key)
    .bind(now + chrono::Duration::seconds(PERMANENT_RETRY_SECS))
    .execute(pool)
    .await?;
    Ok(())
}

async fn fetch_product(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    product: &str,
    now: DateTime<Utc>,
    requests_started: &AtomicUsize,
) -> Result<Option<FetchedBody>> {
    let first_request = requests_started.fetch_add(1, Ordering::SeqCst) == 0;
    http_cache::reserve_request_budget(pool, SOURCE, request_key, now, first_request).await?;
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!(
                "NOAA SWPC {product} request failed: {}",
                error.without_url()
            );
            fetch_runtime::record_error(
                pool,
                SOURCE,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(60)),
            )
            .await?;
            bail!("{message}");
        }
    };

    let status = response.status();
    let etag = header_string(&response, ETAG);
    let last_modified = header_string(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await?;
        return Ok(None);
    }
    if status.is_success() {
        let bytes = match read_body(response).await {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = format!("NOAA SWPC {product} body rejected: {error}");
                record_permanent_error(pool, request_key, now, &message).await?;
                bail!("{message}");
            }
        };
        let sha256 = hex::encode(Sha256::digest(&bytes));
        return Ok(Some(FetchedBody {
            body: bytes,
            etag,
            last_modified,
            sha256,
        }));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
            .or(Some(now + chrono::Duration::seconds(60)));
        let message = format!("NOAA SWPC {product} rate limited: HTTP {status}");
        fetch_runtime::record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::RateLimited,
            &message,
            next,
        )
        .await?;
        return Err(source_backoff(message));
    }
    if status.is_server_error() {
        let message = format!("NOAA SWPC {product} unavailable: HTTP {status}");
        fetch_runtime::record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(SERVER_BACKOFF_SECS)),
        )
        .await?;
        return Err(source_backoff(message));
    }

    let message = format!("NOAA SWPC {product} fetch failed: HTTP {status}");
    record_permanent_error(pool, request_key, now, &message).await?;
    bail!("{message}");
}

// ---------------------------------------------------------------------------
// Feed-state bookkeeping
// ---------------------------------------------------------------------------

async fn mark_feed_attempt(pool: &PgPool, spec: &ProductSpec, now: DateTime<Utc>) -> Result<()> {
    sqlx::query(
        "INSERT INTO space_weather_feed_state
             (source_key, product, last_attempt_at, expected_interval_secs,
              stale_after_secs)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (source_key, product) DO UPDATE SET
             last_attempt_at = EXCLUDED.last_attempt_at,
             expected_interval_secs = EXCLUDED.expected_interval_secs,
             stale_after_secs = EXCLUDED.stale_after_secs",
    )
    .bind(SOURCE)
    .bind(spec.name)
    .bind(now)
    .bind(spec.group.expected_interval_secs())
    .bind(spec.group.stale_after_secs())
    .execute(pool)
    .await?;
    Ok(())
}

async fn mark_feed_success(
    pool: &PgPool,
    spec: &ProductSpec,
    now: DateTime<Utc>,
    last_valid_at: Option<DateTime<Utc>>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO space_weather_feed_state
             (source_key, product, last_success_at, last_attempt_at,
              last_valid_at, last_error, expected_interval_secs,
              stale_after_secs)
         VALUES ($1, $2, $3, $3, $4, NULL, $5, $6)
         ON CONFLICT (source_key, product) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_valid_at = COALESCE(EXCLUDED.last_valid_at,
                                      space_weather_feed_state.last_valid_at),
             last_error = NULL,
             expected_interval_secs = EXCLUDED.expected_interval_secs,
             stale_after_secs = EXCLUDED.stale_after_secs",
    )
    .bind(SOURCE)
    .bind(spec.name)
    .bind(now)
    .bind(last_valid_at)
    .bind(spec.group.expected_interval_secs())
    .bind(spec.group.stale_after_secs())
    .execute(pool)
    .await?;
    Ok(())
}

async fn mark_feed_failure(
    pool: &PgPool,
    spec: &ProductSpec,
    now: DateTime<Utc>,
    error: &str,
) -> Result<()> {
    let error: String = error.chars().take(2_000).collect();
    sqlx::query(
        "INSERT INTO space_weather_feed_state
             (source_key, product, last_attempt_at, last_error,
              expected_interval_secs, stale_after_secs)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (source_key, product) DO UPDATE SET
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = EXCLUDED.last_error,
             expected_interval_secs = EXCLUDED.expected_interval_secs,
             stale_after_secs = EXCLUDED.stale_after_secs",
    )
    .bind(SOURCE)
    .bind(spec.name)
    .bind(now)
    .bind(error)
    .bind(spec.group.expected_interval_secs())
    .bind(spec.group.stale_after_secs())
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Upserts
// ---------------------------------------------------------------------------

struct ProductSync {
    seen: i64,
    changed: i64,
    last_valid_at: Option<DateTime<Utc>>,
}

async fn upsert_observations(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    observations: &[Observation],
    now: DateTime<Utc>,
) -> Result<()> {
    for chunk in observations.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO space_weather_observations
                 (source_key, product, component, valid_at, value, unit, quality,
                  issued_at, fetched_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, observation| {
            row.push_bind(SOURCE)
                .push_bind(observation.product)
                .push_bind(&observation.component)
                .push_bind(observation.valid_at)
                .push_bind(observation.value)
                .push_bind(observation.unit)
                .push_bind(observation.quality)
                .push_bind(observation.issued_at)
                .push_bind(now)
                .push_bind(&observation.raw);
        });
        query.push(
            " ON CONFLICT (source_key, product, component, valid_at) DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 quality = EXCLUDED.quality,
                 issued_at = EXCLUDED.issued_at,
                 fetched_at = EXCLUDED.fetched_at,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Collapses duplicate identities before the batch insert. PostgreSQL rejects
/// an `INSERT ... ON CONFLICT` that touches the same conflict key twice in one
/// statement, so an upstream duplicate must not abort the product. The last
/// finite value wins, matching the observation upsert order.
fn dedupe_observations(observations: Vec<Observation>) -> Vec<Observation> {
    let mut positions: HashMap<(&'static str, String, DateTime<Utc>), usize> = HashMap::new();
    let mut unique: Vec<Observation> = Vec::with_capacity(observations.len());
    for observation in observations {
        let key = (
            observation.product,
            observation.component.clone(),
            observation.valid_at,
        );
        match positions.get(&key).copied() {
            Some(index) => {
                if observation.value.is_finite() {
                    unique[index] = observation;
                }
            }
            None => {
                positions.insert(key, unique.len());
                unique.push(observation);
            }
        }
    }
    unique
}

async fn sync_observations(
    pool: &PgPool,
    observations: Vec<Observation>,
    now: DateTime<Utc>,
) -> Result<ProductSync> {
    let observations = dedupe_observations(observations);
    if observations.is_empty() {
        bail!("NOAA SWPC parser returned no observations");
    }
    let last_valid_at = observations
        .iter()
        .map(|observation| observation.valid_at)
        .max();
    let seen = observations.len() as i64;
    let mut tx = pool.begin().await?;
    upsert_observations(&mut tx, &observations, now).await?;
    tx.commit().await?;
    Ok(ProductSync {
        seen,
        changed: seen,
        last_valid_at,
    })
}

async fn sync_scales(
    pool: &PgPool,
    rows: Vec<ScaleRow>,
    now: DateTime<Utc>,
) -> Result<ProductSync> {
    if rows.is_empty() {
        bail!("NOAA SWPC scales parser returned no rows");
    }
    let last_valid_at = rows
        .iter()
        .filter_map(|row| row.issued_at)
        .max()
        .or_else(|| {
            rows.iter()
                .map(|row| row.valid_on.and_hms_opt(0, 0, 0).unwrap().and_utc())
                .max()
        });
    let seen = rows.len() as i64;
    let mut tx = pool.begin().await?;
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO space_weather_scales
                 (source_key, valid_on, issued_at, lead_day, r_scale, r_text,
                  r_minor_prob, r_major_prob, s_scale, s_text, s_prob, g_scale,
                  g_text, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, scale| {
            row.push_bind(SOURCE)
                .push_bind(scale.valid_on)
                .push_bind(scale.issued_at)
                .push_bind(scale.lead_day)
                .push_bind(scale.r_scale)
                .push_bind(&scale.r_text)
                .push_bind(scale.r_minor_prob)
                .push_bind(scale.r_major_prob)
                .push_bind(scale.s_scale)
                .push_bind(&scale.s_text)
                .push_bind(scale.s_prob)
                .push_bind(scale.g_scale)
                .push_bind(&scale.g_text)
                .push_bind(now);
        });
        query.push(
            " ON CONFLICT (source_key, valid_on, lead_day) DO UPDATE SET
                 issued_at = EXCLUDED.issued_at,
                 r_scale = EXCLUDED.r_scale, r_text = EXCLUDED.r_text,
                 r_minor_prob = EXCLUDED.r_minor_prob,
                 r_major_prob = EXCLUDED.r_major_prob,
                 s_scale = EXCLUDED.s_scale, s_text = EXCLUDED.s_text,
                 s_prob = EXCLUDED.s_prob,
                 g_scale = EXCLUDED.g_scale, g_text = EXCLUDED.g_text,
                 fetched_at = EXCLUDED.fetched_at",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(ProductSync {
        seen,
        changed: seen,
        last_valid_at,
    })
}

async fn sync_alerts(
    pool: &PgPool,
    rows: Vec<AlertRow>,
    now: DateTime<Utc>,
) -> Result<ProductSync> {
    if rows.is_empty() {
        bail!("NOAA SWPC alerts parser returned no rows");
    }
    let last_valid_at = rows.iter().map(|row| row.issue_datetime).max();
    let seen = rows.len() as i64;
    let mut tx = pool.begin().await?;
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO space_weather_alerts
                 (source_key, product_id, issue_datetime, message_code,
                  serial_number, message, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, alert| {
            row.push_bind(SOURCE)
                .push_bind(&alert.product_id)
                .push_bind(alert.issue_datetime)
                .push_bind(&alert.message_code)
                .push_bind(&alert.serial_number)
                .push_bind(&alert.message)
                .push_bind(now);
        });
        query.push(
            " ON CONFLICT (source_key, product_id, issue_datetime) DO UPDATE SET
                 message_code = EXCLUDED.message_code,
                 serial_number = EXCLUDED.serial_number,
                 message = EXCLUDED.message,
                 fetched_at = EXCLUDED.fetched_at",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(ProductSync {
        seen,
        changed: seen,
        last_valid_at,
    })
}

async fn sync_drap(
    pool: &PgPool,
    grid: DrapGrid,
    raw_sha256: &str,
    now: DateTime<Utc>,
) -> Result<ProductSync> {
    let summaries = vec![
        observation(
            P_DRAP_HAF_MAX,
            "poland_bbox",
            grid.valid_at,
            grid.bbox_max.unwrap_or(0.0),
            "MHz",
            "predicted",
            None,
            &Value::Null,
        ),
        observation(
            P_DRAP_HAF_MEAN,
            "poland_bbox",
            grid.valid_at,
            grid.bbox_mean.unwrap_or(0.0),
            "MHz",
            "predicted",
            None,
            &Value::Null,
        ),
    ];
    let seen = 3i64;
    let last_valid_at = Some(grid.valid_at);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO space_weather_grids
             (source_key, product, valid_at, issued_at, lat_min, lat_max,
              lon_min, lon_max, lat_step, lon_step, rows, cols, grid_order,
              values, unit, quality, bbox_max, bbox_mean, fetched_at, raw_sha256)
         VALUES ($1, $2, $3, NULL, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                 $13, 'MHz', 'predicted', $14, $15, $16, $17)
         ON CONFLICT (source_key, product, valid_at) DO UPDATE SET
             issued_at = EXCLUDED.issued_at,
             lat_min = EXCLUDED.lat_min, lat_max = EXCLUDED.lat_max,
             lon_min = EXCLUDED.lon_min, lon_max = EXCLUDED.lon_max,
             lat_step = EXCLUDED.lat_step, lon_step = EXCLUDED.lon_step,
             rows = EXCLUDED.rows, cols = EXCLUDED.cols,
             grid_order = EXCLUDED.grid_order, values = EXCLUDED.values,
             unit = EXCLUDED.unit, quality = EXCLUDED.quality,
             bbox_max = EXCLUDED.bbox_max, bbox_mean = EXCLUDED.bbox_mean,
             fetched_at = EXCLUDED.fetched_at,
             raw_sha256 = EXCLUDED.raw_sha256",
    )
    .bind(SOURCE)
    .bind(P_DRAP_HAF_GRID)
    .bind(grid.valid_at)
    .bind(grid.lat_min)
    .bind(grid.lat_max)
    .bind(grid.lon_min)
    .bind(grid.lon_max)
    .bind(grid.lat_step)
    .bind(grid.lon_step)
    .bind(grid.rows as i32)
    .bind(grid.cols as i32)
    .bind(grid.grid_order)
    .bind(grid.values.clone())
    .bind(grid.bbox_max)
    .bind(grid.bbox_mean)
    .bind(now)
    .bind(raw_sha256)
    .execute(&mut *tx)
    .await?;
    upsert_observations(&mut tx, &summaries, now).await?;
    tx.commit().await?;
    Ok(ProductSync {
        seen,
        changed: seen,
        last_valid_at,
    })
}

async fn sync_parsed(
    pool: &PgPool,
    kind: ProductKind,
    body: &[u8],
    now: DateTime<Utc>,
) -> Result<ProductSync> {
    match kind {
        ProductKind::Kp3h => sync_observations(pool, parse_kp_3h(body)?, now).await,
        ProductKind::Kp1m => sync_observations(pool, parse_kp_1m(body)?, now).await,
        ProductKind::KpForecast => sync_observations(pool, parse_kp_forecast(body)?, now).await,
        ProductKind::Scales => sync_scales(pool, parse_scales(body)?, now).await,
        ProductKind::Alerts => sync_alerts(pool, parse_alerts(body)?, now).await,
        ProductKind::WindSummary => sync_observations(pool, parse_wind_summary(body)?, now).await,
        ProductKind::MagSummary => sync_observations(pool, parse_mag_summary(body)?, now).await,
        ProductKind::F107Summary => sync_observations(pool, parse_f107_summary(body)?, now).await,
        ProductKind::XrayLatest => sync_observations(pool, parse_xray_latest(body)?, now).await,
        ProductKind::DrapHaf => {
            let sha256 = hex::encode(Sha256::digest(body));
            let text = std::str::from_utf8(body)
                .context("NOAA SWPC D-RAP schema change: response is not valid UTF-8")?;
            sync_drap(pool, parse_drap_haf(text)?, &sha256, now).await
        }
        ProductKind::Xray1d => sync_observations(pool, parse_xrays_1d(body)?, now).await,
        ProductKind::Proton1d => sync_observations(pool, parse_protons_1d(body)?, now).await,
        ProductKind::Wind1m => sync_observations(pool, parse_wind_1m(body)?, now).await,
        ProductKind::Mag1m => sync_observations(pool, parse_mag_1m(body)?, now).await,
        ProductKind::F107Daily => sync_observations(pool, parse_f107_30d(body)?, now).await,
        ProductKind::SolarCycle => sync_observations(pool, parse_solar_cycle(body)?, now).await,
        ProductKind::Dst => sync_observations(pool, parse_dst(body)?, now).await,
    }
}

#[allow(clippy::too_many_arguments)]
async fn sync_product(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    spec: &ProductSpec,
    now: DateTime<Utc>,
    requests_started: &AtomicUsize,
) -> Result<Option<ProductSync>> {
    let Some(fetched) = fetch_product(
        pool,
        client,
        url,
        request_key,
        spec.name,
        now,
        requests_started,
    )
    .await?
    else {
        return Ok(None);
    };
    let result = sync_parsed(pool, spec.kind, &fetched.body, now).await;
    let sync = match result {
        Ok(sync) => sync,
        Err(error) => {
            let message = format!("NOAA SWPC {} schema/parse failure: {error}", spec.name);
            record_permanent_error(pool, request_key, now, &message).await?;
            return Err(anyhow!(message));
        }
    };
    fetch_runtime::record_success(
        pool,
        SOURCE,
        request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &fetched.sha256,
    )
    .await?;
    Ok(Some(sync))
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source NOAA_SWPC is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source NOAA_SWPC is not approved (licence status {})",
            policy.license_status
        );
    }

    let base_url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);

    let now = Utc::now();
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let due = due_products(pool, base_url, now).await?;
    if due.is_empty() {
        tracing::info!("NOAA SWPC has no products due");
        return Ok(Some(RunStats::default()));
    }
    let requests_started = AtomicUsize::new(0);

    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .build()?;

    let mut stats = RunStats::default();
    let mut failures: Vec<String> = Vec::new();
    for spec in due {
        let url = product_url(base_url, spec.path);
        let request_key = cache_key(spec);
        if let Some(next) = cache_next_allowed(pool, &request_key).await?
            && next > now
        {
            tracing::info!(
                product = spec.name,
                next_allowed_at = ?next,
                "NOAA SWPC product still in backoff; skipping"
            );
            continue;
        }
        mark_feed_attempt(pool, spec, now).await?;
        match sync_product(
            pool,
            &client,
            &url,
            &request_key,
            spec,
            now,
            &requests_started,
        )
        .await
        {
            Ok(Some(sync)) => {
                stats.seen += sync.seen;
                stats.changed += sync.changed;
                mark_feed_success(pool, spec, now, sync.last_valid_at).await?;
                tracing::info!(
                    product = spec.name,
                    group = spec.group.label(),
                    seen = sync.seen,
                    "NOAA SWPC product synced"
                );
            }
            Ok(None) => {
                mark_feed_success(pool, spec, now, None).await?;
                tracing::info!(
                    product = spec.name,
                    group = spec.group.label(),
                    "NOAA SWPC product not modified"
                );
            }
            Err(error) => {
                if let Some(budget) = http_cache::is_budget_exhausted(&error)
                    && budget.first_request
                {
                    tracing::info!(
                        next_allowed_at = ?budget.next_allowed_at,
                        "NOAA SWPC budget exhausted; skipping run"
                    );
                    let _ =
                        http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                    return Ok(Some(RunStats {
                        skipped: true,
                        ..RunStats::default()
                    }));
                }
                let source_backoff = error.downcast_ref::<SourceBackoff>().is_some()
                    || http_cache::is_budget_exhausted(&error).is_some();
                let message = error.to_string();
                mark_feed_failure(pool, spec, now, &message).await?;
                tracing::error!(product = spec.name, %error, "NOAA SWPC product failed");
                failures.push(format!("{}: {message}", spec.name));
                if source_backoff {
                    // 429 or 5xx: the upstream is throttling/unavailable. Do
                    // not walk into the remaining endpoints in this run.
                    break;
                }
            }
        }
    }

    if failures.is_empty() {
        Ok(Some(stats))
    } else {
        bail!(
            "NOAA SWPC {} product(s) failed: {}",
            failures.len(),
            failures.join("; ")
        )
    }
}
