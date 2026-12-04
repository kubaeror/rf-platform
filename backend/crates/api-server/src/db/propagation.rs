//! Phase C9a NOAA SWPC propagation read queries.
//!
//! One public-domain source (`NOAA_SWPC`) feeds append-only observations,
//! R/S/G scale snapshots, issued alerts, and numeric D-RAP grid snapshots.
//! Missing products are normal: a card returns `null`/empty with `stale`
//! set, and one failed product never fails the whole response.
//!
//! Staleness uses `space_weather_feed_state` when a feed row exists, and
//! otherwise falls back to the latest observation/grid `fetched_at` with the
//! source default (30 minutes).
//!
//! D-RAP is the Highest Affected Frequency for 1 dB vertical absorption in
//! MHz, not an absorption value. The grid is clipped and downsampled here so
//! a full 90x90 snapshot never leaves the API as 8,100 map features.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sqlx::PgPool;

use super::query_error;
use crate::db::stations::Bbox;
use crate::error::ApiError;
use crate::models::{
    PropagationAlert, PropagationAlertsCard, PropagationAlertsResponse, PropagationDrapCard,
    PropagationDrapCell, PropagationDrapResponse, PropagationF107Card, PropagationGeomagneticCard,
    PropagationGridFeature, PropagationGridGeometry, PropagationGridProperties,
    PropagationGridResponse, PropagationObservation, PropagationPoint, PropagationProtonCard,
    PropagationScalesCard, PropagationSeriesResponse, PropagationSolarWindCard, PropagationSource,
    PropagationSourceProduct, PropagationSourcesResponse, PropagationSummary, PropagationXrayCard,
};

/// The only source this API reads.
pub const SOURCE_KEY: &str = "NOAA_SWPC";

/// Default freshness window used when no feed-state row exists yet.
const DEFAULT_STALE_AFTER_SECS: i64 = 1_800;

/// D-RAP grid product and the hard map-feature cap.
const GRID_PRODUCT: &str = "drap_haf_1db";
const GRID_MAX_FEATURES: usize = 2_000;

/// Scalar observation products accepted by the series endpoint.
pub const OBSERVATION_PRODUCTS: [&str; 17] = [
    "kp_3h",
    "kp_1m",
    "kp_forecast",
    "solar_wind_speed",
    "solar_wind_density",
    "imf_bt",
    "imf_bz_gsm",
    "xray_flux",
    "xray_flare",
    "proton_flux",
    "f107",
    "solar_cycle_ssn",
    "solar_cycle_ssn_smoothed",
    "solar_cycle_f107",
    "dst",
    "drap_haf_max",
    "drap_haf_mean",
];

pub const OBSERVATIONS_DEFAULT_HOURS: i64 = 168;
pub const OBSERVATIONS_MAX_HOURS: i64 = 720;
/// Monthly solar-cycle and F10.7 series need at least a full year.
pub const OBSERVATIONS_SOLAR_CYCLE_MAX_HOURS: i64 = 8_760;
pub const OBSERVATIONS_DEFAULT_LIMIT: u32 = 5_000;
pub const OBSERVATIONS_MAX_LIMIT: u32 = 5_000;

pub const ALERTS_DEFAULT_LIMIT: u32 = 20;
pub const ALERTS_MAX_LIMIT: u32 = 200;

pub const GRID_DEFAULT_STEP: u32 = 1;
pub const GRID_MAX_STEP: u32 = 10;

const SUMMARY_ALERT_LIMIT: i64 = 5;

/// Whether `product` is a scalar product exposed by the series endpoint.
pub fn is_known_product(product: &str) -> bool {
    OBSERVATION_PRODUCTS.contains(&product)
}

/// The default channel for multi-channel series. Omitting `component` must not
/// silently mix X-ray bands or proton energy thresholds.
pub fn default_component(product: &str) -> Option<&'static str> {
    match product {
        "xray_flux" | "xray_flare" => Some("0.1-0.8nm"),
        "proton_flux" => Some(">=10 MeV"),
        "f107" => Some("2800MHz"),
        "solar_cycle_ssn" | "solar_cycle_ssn_smoothed" | "solar_cycle_f107" => Some("monthly"),
        "drap_haf_max" | "drap_haf_mean" => Some("poland_bbox"),
        _ => None,
    }
}

const XRAY_COMPONENTS: [&str; 2] = ["0.05-0.4nm", "0.1-0.8nm"];
const PROTON_COMPONENTS: [&str; 8] = [
    ">=1 MeV",
    ">=5 MeV",
    ">=10 MeV",
    ">=30 MeV",
    ">=50 MeV",
    ">=60 MeV",
    ">=100 MeV",
    ">=500 MeV",
];

/// Whether the requested channel exists for this product. Scalar products have
/// no selectable channel and reject an explicit `component`.
pub fn component_is_valid(product: &str, component: &str) -> bool {
    if component.is_empty() {
        return false;
    }
    match product {
        "xray_flux" => XRAY_COMPONENTS.contains(&component),
        "xray_flare" => component == "0.1-0.8nm",
        "proton_flux" => PROTON_COMPONENTS.contains(&component),
        "f107" => component == "2800MHz",
        "solar_cycle_ssn" | "solar_cycle_ssn_smoothed" | "solar_cycle_f107" => {
            component == "monthly"
        }
        "drap_haf_max" | "drap_haf_mean" => component == "poland_bbox",
        _ => false,
    }
}

/// Monthly context products keep a longer window than the 30-day cap used by
/// the high-cadence scalar products.
pub fn max_hours_for(product: &str) -> i64 {
    match product {
        "f107" | "solar_cycle_ssn" | "solar_cycle_ssn_smoothed" | "solar_cycle_f107" => {
            OBSERVATIONS_SOLAR_CYCLE_MAX_HOURS
        }
        _ => OBSERVATIONS_MAX_HOURS,
    }
}

/// Feed products that can produce an observation product. Summary feeds and
/// full-resolution feeds both write the same observation state, so either a
/// fresh fast feed or a fresh slow feed keeps the card fresh.
fn producers_for(product: &str) -> &'static [&'static str] {
    match product {
        "kp_3h" => &["kp_3h"],
        "kp_1m" => &["kp_1m"],
        "kp_forecast" => &["kp_forecast"],
        "solar_wind_speed" | "solar_wind_density" => &["solar_wind_speed_summary", "solar_wind_1m"],
        "imf_bt" | "imf_bz_gsm" => &["solar_wind_mag_summary", "solar_wind_mag_1m"],
        "xray_flux" => &["xray_latest", "xray_1d"],
        "xray_flare" => &["xray_latest"],
        "proton_flux" => &["proton_1d"],
        "f107" => &["f107_summary", "f107_30d"],
        "solar_cycle_ssn" | "solar_cycle_ssn_smoothed" | "solar_cycle_f107" => &["solar_cycle"],
        "dst" => &["dst"],
        "drap_haf_max" | "drap_haf_mean" => &["drap_haf"],
        _ => &[],
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ObservationRow {
    id: i64,
    product: String,
    component: String,
    valid_at: DateTime<Utc>,
    value: Option<f64>,
    unit: String,
    quality: String,
    issued_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
}

impl From<ObservationRow> for PropagationObservation {
    fn from(row: ObservationRow) -> Self {
        Self {
            id: row.id,
            product: row.product,
            component: row.component,
            valid_at: row.valid_at,
            value: row.value,
            unit: row.unit,
            quality: row.quality,
            issued_at: row.issued_at,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ScaleRow {
    valid_on: NaiveDate,
    issued_at: Option<DateTime<Utc>>,
    lead_day: i16,
    r_scale: Option<i16>,
    r_text: Option<String>,
    s_scale: Option<i16>,
    s_text: Option<String>,
    g_scale: Option<i16>,
    g_text: Option<String>,
    fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct AlertRow {
    id: i64,
    product_id: String,
    issue_datetime: DateTime<Utc>,
    message_code: Option<String>,
    serial_number: Option<String>,
    message: String,
    fetched_at: DateTime<Utc>,
}

impl From<AlertRow> for PropagationAlert {
    fn from(row: AlertRow) -> Self {
        Self {
            id: row.id,
            product_id: row.product_id,
            issue_datetime: row.issue_datetime,
            message_code: row.message_code,
            serial_number: row.serial_number,
            message: row.message,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FeedRow {
    product: String,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    last_valid_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    expected_interval_secs: i32,
    stale_after_secs: i32,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct GridRow {
    valid_at: DateTime<Utc>,
    lat_min: f64,
    lat_max: f64,
    lon_min: f64,
    lon_max: f64,
    lat_step: f64,
    lon_step: f64,
    rows: i32,
    cols: i32,
    values: Vec<f32>,
    bbox_max: Option<f64>,
    bbox_mean: Option<f64>,
    fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SourceRow {
    key: String,
    name: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    data_freshness: String,
    enabled: bool,
    license_status: String,
    refresh_interval_secs: Option<i32>,
    stale_after_secs: Option<i32>,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
}

// ---------------------------------------------------------------------------
// Freshness
// ---------------------------------------------------------------------------

async fn load_feed_states(pool: &PgPool) -> Result<HashMap<String, FeedRow>, ApiError> {
    let rows = sqlx::query_as::<_, FeedRow>(
        "SELECT product, last_success_at, last_attempt_at, last_valid_at, last_error,
                expected_interval_secs, stale_after_secs
         FROM space_weather_feed_state
         WHERE source_key = $1",
    )
    .bind(SOURCE_KEY)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation feed state",
            "propagation feed state query failed",
            "propagation data unavailable",
            error,
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| (row.product.clone(), row))
        .collect())
}

fn feed_is_stale(feed: &FeedRow, now: DateTime<Utc>) -> bool {
    feed.last_success_at.is_none_or(|last_success_at| {
        now.signed_duration_since(last_success_at)
            > Duration::seconds(i64::from(feed.stale_after_secs))
    })
}

/// Fresh when any producer feed is fresh. With no feed rows at all, fall back
/// to the latest stored row's `fetched_at` and the source default window.
fn group_is_stale(
    producers: &[&str],
    feeds: &HashMap<String, FeedRow>,
    now: DateTime<Utc>,
    fallback_fetched_at: Option<DateTime<Utc>>,
) -> bool {
    let mut saw_feed = false;
    for producer in producers {
        if let Some(feed) = feeds.get(*producer) {
            saw_feed = true;
            if !feed_is_stale(feed, now) {
                return false;
            }
        }
    }
    if saw_feed {
        return true;
    }
    fallback_fetched_at.is_none_or(|fetched_at| {
        now.signed_duration_since(fetched_at) > Duration::seconds(DEFAULT_STALE_AFTER_SECS)
    })
}

fn value_is_stale(
    present: bool,
    fetched_at: Option<DateTime<Utc>>,
    producers: &[&str],
    feeds: &HashMap<String, FeedRow>,
    now: DateTime<Utc>,
) -> bool {
    if !present {
        return true;
    }
    group_is_stale(producers, feeds, now, fetched_at)
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

async fn latest_observation(
    pool: &PgPool,
    product: &str,
    component: Option<&str>,
) -> Result<Option<ObservationRow>, ApiError> {
    sqlx::query_as::<_, ObservationRow>(
        "SELECT id, product, component, valid_at, value, unit, quality, issued_at,
                fetched_at
         FROM space_weather_observations
         WHERE source_key = $1 AND product = $2
           AND ($3::text IS NULL OR component = $3)
         ORDER BY valid_at DESC, id DESC
         LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .bind(product)
    .bind(component)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation latest observation",
            "propagation observation query failed",
            "propagation data unavailable",
            error,
        )
    })
}

async fn latest_scales(pool: &PgPool) -> Result<Option<ScaleRow>, ApiError> {
    sqlx::query_as::<_, ScaleRow>(
        "SELECT valid_on, issued_at, lead_day, r_scale, r_text, s_scale, s_text,
                g_scale, g_text, fetched_at
         FROM space_weather_scales
         WHERE source_key = $1
         ORDER BY (lead_day = 0) DESC, valid_on DESC, lead_day ASC
         LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation scales",
            "propagation scales query failed",
            "propagation data unavailable",
            error,
        )
    })
}

async fn load_alerts(pool: &PgPool, limit: i64) -> Result<Vec<AlertRow>, ApiError> {
    sqlx::query_as::<_, AlertRow>(
        "SELECT id, product_id, issue_datetime, message_code, serial_number,
                message, fetched_at
         FROM space_weather_alerts
         WHERE source_key = $1
         ORDER BY issue_datetime DESC, id DESC
         LIMIT $2",
    )
    .bind(SOURCE_KEY)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation alerts",
            "propagation alert query failed",
            "propagation data unavailable",
            error,
        )
    })
}

async fn latest_grid(pool: &PgPool) -> Result<Option<GridRow>, ApiError> {
    sqlx::query_as::<_, GridRow>(
        "SELECT valid_at, lat_min, lat_max, lon_min, lon_max, lat_step, lon_step,
                rows, cols, values, bbox_max, bbox_mean, fetched_at
         FROM space_weather_grids
         WHERE source_key = $1 AND product = $2
         ORDER BY valid_at DESC, id DESC
         LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .bind(GRID_PRODUCT)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation D-RAP grid",
            "propagation D-RAP grid query failed",
            "propagation data unavailable",
            error,
        )
    })
}

/// The ingest-computed Poland summary only; avoids selecting the full 8,100
/// value grid for the dashboard summary.
#[derive(Debug, Clone, sqlx::FromRow)]
struct GridSummaryRow {
    valid_at: DateTime<Utc>,
    bbox_max: Option<f64>,
    bbox_mean: Option<f64>,
    fetched_at: DateTime<Utc>,
}

async fn latest_grid_summary(pool: &PgPool) -> Result<Option<GridSummaryRow>, ApiError> {
    sqlx::query_as::<_, GridSummaryRow>(
        "SELECT valid_at, bbox_max, bbox_mean, fetched_at
         FROM space_weather_grids
         WHERE source_key = $1 AND product = $2
         ORDER BY valid_at DESC, id DESC
         LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .bind(GRID_PRODUCT)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation D-RAP grid summary",
            "propagation D-RAP grid summary query failed",
            "propagation data unavailable",
            error,
        )
    })
}

// ---------------------------------------------------------------------------
// Summary
// ---------------------------------------------------------------------------

fn xray_class(flux: f64) -> String {
    const BANDS: [(char, f64); 5] = [
        ('A', 1e-8),
        ('B', 1e-7),
        ('C', 1e-6),
        ('M', 1e-5),
        ('X', 1e-4),
    ];

    let mut index = BANDS
        .iter()
        .rposition(|(_, base)| flux >= *base)
        .unwrap_or(0);
    let mut value = flux / BANDS[index].1;
    // Solar classes never read C10.0, M10.0, ...; one decimal rounding must
    // promote to the next decade instead (9.99e-6 -> M1.0, not C10.0).
    while index + 1 < BANDS.len() && (value * 10.0).round() / 10.0 >= 10.0 {
        index += 1;
        value = flux / BANDS[index].1;
    }

    format!("{}{value:.1}", BANDS[index].0)
}

/// D-RAP `real` values carry f32 noise (7.2 becomes 7.1999998); the API
/// contract is one decimal MHz.
fn round_haf(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn latest_valid_at(rows: &[Option<&ObservationRow>]) -> Option<DateTime<Utc>> {
    rows.iter()
        .filter_map(|row| row.as_ref().map(|row| row.valid_at))
        .max()
}

fn observation_value(row: &Option<ObservationRow>) -> Option<f64> {
    row.as_ref().and_then(|row| row.value)
}

fn observation_fetched_at(row: &Option<ObservationRow>) -> Option<DateTime<Utc>> {
    row.as_ref().map(|row| row.fetched_at)
}

/// Current propagation cards. Missing products return `null`/empty with
/// per-card `stale` flags; this function does not turn a missing product into
/// an error.
pub async fn summary(pool: &PgPool) -> Result<PropagationSummary, ApiError> {
    let now = Utc::now();
    let feeds = load_feed_states(pool).await?;

    let kp_estimated = latest_observation(pool, "kp_1m", None).await?;
    let kp_3h = latest_observation(pool, "kp_3h", None).await?;
    let speed = latest_observation(pool, "solar_wind_speed", None).await?;
    let density = latest_observation(pool, "solar_wind_density", None).await?;
    let bt = latest_observation(pool, "imf_bt", None).await?;
    let bz = latest_observation(pool, "imf_bz_gsm", None).await?;
    let xray = latest_observation(pool, "xray_flux", Some("0.1-0.8nm")).await?;
    let proton = latest_observation(pool, "proton_flux", Some(">=10 MeV")).await?;
    let f107 = latest_observation(pool, "f107", None).await?;
    let drap_max = latest_observation(pool, "drap_haf_max", Some("poland_bbox")).await?;
    let drap_mean = latest_observation(pool, "drap_haf_mean", Some("poland_bbox")).await?;
    let scales = latest_scales(pool).await?;
    let grid = latest_grid_summary(pool).await?;
    let alert_rows = load_alerts(pool, SUMMARY_ALERT_LIMIT).await?;
    let alerts: Vec<PropagationAlert> = alert_rows.into_iter().map(Into::into).collect();

    let kp_estimated_value = observation_value(&kp_estimated);
    let kp_3h_value = observation_value(&kp_3h);
    let speed_value = observation_value(&speed);
    let density_value = observation_value(&density);
    let bt_value = observation_value(&bt);
    let bz_value = observation_value(&bz);
    let xray_flux = observation_value(&xray);
    let proton_value = observation_value(&proton);
    let f107_value = observation_value(&f107);

    let geomagnetic = PropagationGeomagneticCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: latest_valid_at(&[kp_estimated.as_ref(), kp_3h.as_ref()]),
        stale: value_is_stale(
            kp_estimated_value.is_some(),
            observation_fetched_at(&kp_estimated),
            producers_for("kp_1m"),
            &feeds,
            now,
        ) || value_is_stale(
            kp_3h_value.is_some(),
            observation_fetched_at(&kp_3h),
            producers_for("kp_3h"),
            &feeds,
            now,
        ),
        kp_estimated: kp_estimated_value,
        kp_estimated_at: kp_estimated.as_ref().map(|row| row.valid_at),
        kp_3h: kp_3h_value,
        kp_3h_valid_at: kp_3h.as_ref().map(|row| row.valid_at),
    };

    let scales_card = PropagationScalesCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: scales
            .as_ref()
            .map(|row| row.issued_at.unwrap_or(row.fetched_at)),
        stale: value_is_stale(
            scales.is_some(),
            scales.as_ref().map(|row| row.fetched_at),
            &["scales"],
            &feeds,
            now,
        ),
        valid_on: scales.as_ref().map(|row| row.valid_on),
        lead_day: scales.as_ref().map(|row| row.lead_day),
        r_scale: scales.as_ref().and_then(|row| row.r_scale),
        r_text: scales.as_ref().and_then(|row| row.r_text.clone()),
        s_scale: scales.as_ref().and_then(|row| row.s_scale),
        s_text: scales.as_ref().and_then(|row| row.s_text.clone()),
        g_scale: scales.as_ref().and_then(|row| row.g_scale),
        g_text: scales.as_ref().and_then(|row| row.g_text.clone()),
    };

    let solar_wind = PropagationSolarWindCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: latest_valid_at(&[speed.as_ref(), density.as_ref(), bt.as_ref(), bz.as_ref()]),
        stale: value_is_stale(
            speed_value.is_some(),
            observation_fetched_at(&speed),
            producers_for("solar_wind_speed"),
            &feeds,
            now,
        ) || value_is_stale(
            density_value.is_some(),
            observation_fetched_at(&density),
            producers_for("solar_wind_density"),
            &feeds,
            now,
        ) || value_is_stale(
            bt_value.is_some(),
            observation_fetched_at(&bt),
            producers_for("imf_bt"),
            &feeds,
            now,
        ) || value_is_stale(
            bz_value.is_some(),
            observation_fetched_at(&bz),
            producers_for("imf_bz_gsm"),
            &feeds,
            now,
        ),
        speed_kms: speed_value,
        density_pcm3: density_value,
        bt_nt: bt_value,
        bz_nt: bz_value,
    };

    let xray_card = PropagationXrayCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: xray.as_ref().map(|row| row.valid_at),
        stale: value_is_stale(
            xray_flux.is_some(),
            observation_fetched_at(&xray),
            producers_for("xray_flux"),
            &feeds,
            now,
        ),
        class: xray_flux.map(xray_class),
        flux_wm2: xray_flux,
    };

    let proton_card = PropagationProtonCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: proton.as_ref().map(|row| row.valid_at),
        stale: value_is_stale(
            proton_value.is_some(),
            observation_fetched_at(&proton),
            producers_for("proton_flux"),
            &feeds,
            now,
        ),
        ge10mev_pfu: proton_value,
    };

    let drap_max_value =
        observation_value(&drap_max).or_else(|| grid.as_ref().and_then(|grid| grid.bbox_max));
    let drap_mean_value =
        observation_value(&drap_mean).or_else(|| grid.as_ref().and_then(|grid| grid.bbox_mean));
    let drap_fetched_at = [
        observation_fetched_at(&drap_max),
        observation_fetched_at(&drap_mean),
        grid.as_ref().map(|grid| grid.fetched_at),
    ]
    .into_iter()
    .flatten()
    .max();
    let drap_as_of = latest_valid_at(&[drap_max.as_ref(), drap_mean.as_ref()])
        .or_else(|| grid.as_ref().map(|grid| grid.valid_at));
    let drap = PropagationDrapCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: drap_as_of,
        stale: value_is_stale(
            drap_max_value.is_some() || drap_mean_value.is_some(),
            drap_fetched_at,
            producers_for("drap_haf_max"),
            &feeds,
            now,
        ),
        poland_haf_max_mhz: drap_max_value,
        poland_haf_mean_mhz: drap_mean_value,
    };

    let f107_card = PropagationF107Card {
        source_key: SOURCE_KEY.to_string(),
        as_of: f107.as_ref().map(|row| row.valid_at),
        stale: value_is_stale(
            f107_value.is_some(),
            observation_fetched_at(&f107),
            producers_for("f107"),
            &feeds,
            now,
        ),
        sfu: f107_value,
    };

    let alerts_card = PropagationAlertsCard {
        source_key: SOURCE_KEY.to_string(),
        as_of: alerts.first().map(|alert| alert.issue_datetime),
        stale: group_is_stale(
            &["alerts"],
            &feeds,
            now,
            alerts.first().map(|alert| alert.fetched_at),
        ),
        alerts,
    };

    Ok(PropagationSummary {
        source_key: SOURCE_KEY.to_string(),
        generated_at: now,
        geomagnetic,
        scales: scales_card,
        solar_wind,
        xray: xray_card,
        proton: proton_card,
        drap,
        f107: f107_card,
        alerts: alerts_card,
    })
}

// ---------------------------------------------------------------------------
// Series and alerts
// ---------------------------------------------------------------------------

/// One product's time series inside the requested window, oldest first with
/// `id` as the stable tie-break. The SQL component filter is applied before
/// `LIMIT`, so a channel never consumes another channel's row budget.
pub async fn observations(
    pool: &PgPool,
    product: &str,
    component: Option<&str>,
    hours: i64,
    limit: i64,
) -> Result<PropagationSeriesResponse, ApiError> {
    let now = Utc::now();
    let since = now - Duration::hours(hours);
    let feeds = load_feed_states(pool).await?;

    let rows = sqlx::query_as::<_, ObservationRow>(
        "SELECT id, product, component, valid_at, value, unit, quality, issued_at,
                fetched_at
         FROM (
             SELECT id, product, component, valid_at, value, unit, quality,
                    issued_at, fetched_at
             FROM space_weather_observations
             WHERE source_key = $1 AND product = $2 AND valid_at >= $3
               AND ($5::text IS NULL OR component = $5)
             ORDER BY valid_at DESC, id DESC
             LIMIT $4
         ) recent
         ORDER BY valid_at ASC, id ASC",
    )
    .bind(SOURCE_KEY)
    .bind(product)
    .bind(since)
    .bind(limit + 1)
    .bind(component)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation observation series",
            "propagation observation series failed",
            "propagation data unavailable",
            error,
        )
    })?;

    let mut rows = rows;
    let truncated = rows.len() as i64 > limit;
    if truncated {
        // The outer query is ascending, so the oldest of the limit+1 newest
        // rows is first and must be dropped to keep the newest `limit`.
        rows.remove(0);
    }

    let items: Vec<PropagationObservation> = rows.into_iter().map(Into::into).collect();
    let as_of = items.last().map(|item| item.valid_at);
    let stale = match items.last() {
        Some(last) => value_is_stale(
            true,
            Some(last.fetched_at),
            producers_for(product),
            &feeds,
            now,
        ),
        None => group_is_stale(producers_for(product), &feeds, now, None),
    };

    Ok(PropagationSeriesResponse {
        source_key: SOURCE_KEY.to_string(),
        generated_at: now,
        product: product.to_string(),
        component: component.map(str::to_string),
        hours,
        limit,
        returned: items.len() as i64,
        truncated,
        as_of,
        stale,
        items,
    })
}

/// Recent alerts/watches/warnings, newest first.
pub async fn alerts(pool: &PgPool, limit: i64) -> Result<PropagationAlertsResponse, ApiError> {
    let now = Utc::now();
    let feeds = load_feed_states(pool).await?;
    let rows = load_alerts(pool, limit).await?;
    let alerts: Vec<PropagationAlert> = rows.into_iter().map(Into::into).collect();
    let as_of = alerts.first().map(|alert| alert.issue_datetime);
    let stale = group_is_stale(
        &["alerts"],
        &feeds,
        now,
        alerts.first().map(|alert| alert.fetched_at),
    );

    Ok(PropagationAlertsResponse {
        source_key: SOURCE_KEY.to_string(),
        generated_at: now,
        as_of,
        stale,
        alerts,
    })
}

// ---------------------------------------------------------------------------
// D-RAP geometry
// ---------------------------------------------------------------------------

/// Picks the cell centre nearest to a point using the grid metadata.
fn nearest_cell(grid: &GridRow, lat: f64, lon: f64) -> Option<PropagationDrapCell> {
    let rows = usize::try_from(grid.rows).ok()?;
    let cols = usize::try_from(grid.cols).ok()?;
    if rows == 0 || cols == 0 || !grid.lat_step.is_finite() || !grid.lon_step.is_finite() {
        return None;
    }

    let row = ((grid.lat_max - lat) / grid.lat_step)
        .round()
        .clamp(0.0, (rows - 1) as f64) as usize;
    let column = ((lon - grid.lon_min) / grid.lon_step)
        .round()
        .clamp(0.0, (cols - 1) as f64) as usize;
    let value = *grid.values.get(row * cols + column)?;

    Some(PropagationDrapCell {
        lat: grid.lat_max - row as f64 * grid.lat_step,
        lon: grid.lon_min + column as f64 * grid.lon_step,
        haf_mhz: round_haf(f64::from(value)),
    })
}

/// Clips to cells whose centre is inside `bbox`, then applies the requested
/// stride and increases it until at most 2,000 features remain.
fn clip_grid(
    grid: &GridRow,
    bbox: Option<Bbox>,
    requested_step: u32,
) -> (Vec<PropagationGridFeature>, u32) {
    let rows = usize::try_from(grid.rows).unwrap_or(0);
    let cols = usize::try_from(grid.cols).unwrap_or(0);
    let mut row_indexes = Vec::new();
    let mut column_indexes = Vec::new();

    for row in 0..rows {
        let lat = grid.lat_max - row as f64 * grid.lat_step;
        if bbox.is_none_or(|bbox| (bbox.min_lat..=bbox.max_lat).contains(&lat)) {
            row_indexes.push(row);
        }
    }
    for column in 0..cols {
        let lon = grid.lon_min + column as f64 * grid.lon_step;
        if bbox.is_none_or(|bbox| (bbox.min_lon..=bbox.max_lon).contains(&lon)) {
            column_indexes.push(column);
        }
    }

    let mut stride = usize::try_from(requested_step.max(1)).unwrap_or(1);
    loop {
        let sampled_rows = row_indexes.len().div_ceil(stride);
        let sampled_columns = column_indexes.len().div_ceil(stride);
        if sampled_rows * sampled_columns <= GRID_MAX_FEATURES {
            break;
        }
        stride += 1;
    }

    let half_lat = grid.lat_step / 2.0;
    let half_lon = grid.lon_step / 2.0;
    let mut features = Vec::new();

    for &row in row_indexes.iter().step_by(stride) {
        let lat = grid.lat_max - row as f64 * grid.lat_step;
        for &column in column_indexes.iter().step_by(stride) {
            let lon = grid.lon_min + column as f64 * grid.lon_step;
            let Some(value) = grid.values.get(row * cols + column) else {
                continue;
            };

            let south = (lat - half_lat).max(-90.0);
            let north = (lat + half_lat).min(90.0);
            let west = (lon - half_lon).max(-180.0);
            let east = (lon + half_lon).min(180.0);

            features.push(PropagationGridFeature {
                kind: "Feature",
                geometry: PropagationGridGeometry {
                    kind: "Polygon",
                    coordinates: vec![vec![
                        [west, south],
                        [east, south],
                        [east, north],
                        [west, north],
                        [west, south],
                    ]],
                },
                properties: PropagationGridProperties {
                    haf_mhz: round_haf(f64::from(*value)),
                    lat,
                    lon,
                    valid_at: grid.valid_at,
                },
            });
        }
    }

    (features, stride as u32)
}

/// Nearest D-RAP cell for a point plus the ingest-computed Poland summary.
pub async fn drap(pool: &PgPool, lat: f64, lon: f64) -> Result<PropagationDrapResponse, ApiError> {
    let now = Utc::now();
    let feeds = load_feed_states(pool).await?;
    let grid = latest_grid(pool).await?;

    let cell = grid.as_ref().and_then(|grid| nearest_cell(grid, lat, lon));

    let mut poland_max = grid.as_ref().and_then(|grid| grid.bbox_max);
    let mut poland_mean = grid.as_ref().and_then(|grid| grid.bbox_mean);
    let mut summary_valid_at = grid.as_ref().map(|grid| grid.valid_at);
    let mut summary_fetched_at = grid.as_ref().map(|grid| grid.fetched_at);

    // Older snapshots may predate the ingest summary; fall back to the scalar
    // observations without recomputing the grid.
    if poland_max.is_none() || poland_mean.is_none() {
        let max_observation = latest_observation(pool, "drap_haf_max", Some("poland_bbox")).await?;
        let mean_observation =
            latest_observation(pool, "drap_haf_mean", Some("poland_bbox")).await?;
        poland_max = poland_max.or_else(|| observation_value(&max_observation));
        poland_mean = poland_mean.or_else(|| observation_value(&mean_observation));
        summary_valid_at = latest_valid_at(&[max_observation.as_ref(), mean_observation.as_ref()])
            .or(summary_valid_at);
        summary_fetched_at = [
            summary_fetched_at,
            observation_fetched_at(&max_observation),
            observation_fetched_at(&mean_observation),
        ]
        .into_iter()
        .flatten()
        .max();
    }

    Ok(PropagationDrapResponse {
        source_key: SOURCE_KEY.to_string(),
        generated_at: now,
        as_of: summary_valid_at,
        stale: value_is_stale(
            cell.is_some() || poland_max.is_some() || poland_mean.is_some(),
            summary_fetched_at,
            producers_for("drap_haf_max"),
            &feeds,
            now,
        ),
        requested: PropagationPoint { lat, lon },
        cell,
        poland_haf_max_mhz: poland_max,
        poland_haf_mean_mhz: poland_mean,
    })
}

/// Clipped/downsampled D-RAP GeoJSON. A missing grid returns an empty
/// FeatureCollection, not an error.
pub async fn drap_grid(
    pool: &PgPool,
    bbox: Option<Bbox>,
    step: u32,
) -> Result<PropagationGridResponse, ApiError> {
    let now = Utc::now();
    let feeds = load_feed_states(pool).await?;
    let grid = latest_grid(pool).await?;

    let requested_bbox = bbox.map(|bbox| [bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat]);

    match grid {
        Some(grid) => {
            let (features, effective_step) = clip_grid(&grid, bbox, step);
            let count = features.len();
            let response_bbox = requested_bbox.or(Some([
                grid.lon_min,
                grid.lat_min,
                grid.lon_max,
                grid.lat_max,
            ]));

            Ok(PropagationGridResponse {
                kind: "FeatureCollection",
                source_key: SOURCE_KEY.to_string(),
                generated_at: now,
                as_of: Some(grid.valid_at),
                stale: value_is_stale(
                    true,
                    Some(grid.fetched_at),
                    producers_for("drap_haf_max"),
                    &feeds,
                    now,
                ),
                bbox: response_bbox,
                step: effective_step,
                count,
                features,
            })
        }
        None => Ok(PropagationGridResponse {
            kind: "FeatureCollection",
            source_key: SOURCE_KEY.to_string(),
            generated_at: now,
            as_of: None,
            stale: group_is_stale(producers_for("drap_haf_max"), &feeds, now, None),
            bbox: requested_bbox,
            step: step.max(1),
            count: 0,
            features: Vec::new(),
        }),
    }
}

// ---------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------

/// Source licence/attribution metadata plus per-product freshness.
pub async fn sources(pool: &PgPool) -> Result<PropagationSourcesResponse, ApiError> {
    let now = Utc::now();
    let source = sqlx::query_as::<_, SourceRow>(
        "SELECT s.key, s.name, s.license, s.attribution, s.terms_url,
                s.data_freshness, s.enabled, s.license_status,
                s.refresh_interval_secs, s.stale_after_secs,
                f.last_success_at, f.last_attempt_at, f.last_error
         FROM source_catalog s
         LEFT JOIN source_freshness f ON f.source_key = s.key
         WHERE s.key = $1",
    )
    .bind(SOURCE_KEY)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "propagation sources",
            "propagation sources query failed",
            "propagation data unavailable",
            error,
        )
    })?;

    let feeds = load_feed_states(pool).await?;
    let Some(source) = source else {
        return Ok(PropagationSourcesResponse {
            generated_at: now,
            sources: Vec::new(),
        });
    };

    let mut products: Vec<PropagationSourceProduct> = feeds
        .values()
        .map(|feed| PropagationSourceProduct {
            product: feed.product.clone(),
            last_success_at: feed.last_success_at,
            last_attempt_at: feed.last_attempt_at,
            last_valid_at: feed.last_valid_at,
            last_error: feed.last_error.clone(),
            expected_interval_secs: feed.expected_interval_secs,
            stale_after_secs: feed.stale_after_secs,
            stale: feed_is_stale(feed, now),
        })
        .collect();
    products.sort_by(|left, right| left.product.cmp(&right.product));

    let source_stale = if products.is_empty() {
        source.last_success_at.is_none_or(|last_success_at| {
            now.signed_duration_since(last_success_at)
                > Duration::seconds(i64::from(
                    source
                        .stale_after_secs
                        .unwrap_or(DEFAULT_STALE_AFTER_SECS as i32),
                ))
        })
    } else {
        products.iter().all(|product| product.stale)
    };
    let last_success_at = products
        .iter()
        .filter_map(|product| product.last_success_at)
        .max()
        .or(source.last_success_at);

    Ok(PropagationSourcesResponse {
        generated_at: now,
        sources: vec![PropagationSource {
            key: source.key,
            name: source.name,
            license: source.license,
            attribution: source.attribution,
            terms_url: source.terms_url,
            data_freshness: source.data_freshness,
            enabled: source.enabled,
            license_status: source.license_status,
            refresh_interval_secs: source.refresh_interval_secs,
            stale_after_secs: source.stale_after_secs,
            last_success_at,
            last_attempt_at: source.last_attempt_at,
            last_error: source.last_error,
            stale: source_stale,
            products,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn test_grid(rows: i32, cols: i32) -> GridRow {
        let mut values = Vec::with_capacity((rows * cols) as usize);
        for row in 0..rows {
            for column in 0..cols {
                values.push((row * 100 + column) as f32);
            }
        }
        GridRow {
            valid_at: Utc.with_ymd_and_hms(2026, 12, 4, 9, 31, 0).unwrap(),
            lat_min: -89.0,
            lat_max: 89.0,
            lon_min: -178.0,
            lon_max: 178.0,
            lat_step: 2.0,
            lon_step: 4.0,
            rows,
            cols,
            values,
            bbox_max: Some(1.0),
            bbox_mean: Some(1.0),
            fetched_at: Utc.with_ymd_and_hms(2026, 12, 4, 9, 40, 0).unwrap(),
        }
    }

    #[test]
    fn nearest_cell_rounds_to_the_closest_centre() {
        let grid = test_grid(90, 90);
        let cell = nearest_cell(&grid, 52.2, 21.1).expect("nearest cell");
        assert_eq!(cell.lat, 53.0);
        assert_eq!(cell.lon, 22.0);
        assert_eq!(cell.haf_mhz, f64::from(18 * 100 + 50));
    }

    #[test]
    fn nearest_cell_clamps_out_of_grid_points() {
        let grid = test_grid(90, 90);
        let north = nearest_cell(&grid, 89.0, 178.0).expect("north east");
        assert_eq!(north.lat, 89.0);
        assert_eq!(north.lon, 178.0);
        let south = nearest_cell(&grid, -89.0, -178.0).expect("south west");
        assert_eq!(south.lat, -89.0);
        assert_eq!(south.lon, -178.0);
    }

    #[test]
    fn clip_grid_clips_poland_and_enforces_the_feature_cap() {
        let grid = test_grid(90, 90);
        let bbox = Bbox {
            min_lon: 14.0,
            min_lat: 49.0,
            max_lon: 24.0,
            max_lat: 55.0,
        };
        let (features, step) = clip_grid(&grid, Some(bbox), 1);
        assert_eq!(step, 1);
        assert_eq!(features.len(), 12);
        assert_eq!(features[0].properties.lat, 55.0);
        assert_eq!(features[0].properties.lon, 14.0);

        let (full, step) = clip_grid(&grid, None, 1);
        assert_eq!(step, 3);
        assert_eq!(full.len(), 900);
        assert!(full.len() <= GRID_MAX_FEATURES);

        let (strided, step) = clip_grid(&grid, Some(bbox), 10);
        assert_eq!(step, 10);
        assert_eq!(strided.len(), 1);
    }

    #[test]
    fn xray_class_uses_decade_bands() {
        assert_eq!(xray_class(7.6e-7), "B7.6");
        assert_eq!(xray_class(1.0e-6), "C1.0");
        assert_eq!(xray_class(2.5e-5), "M2.5");
        assert_eq!(xray_class(1.0e-4), "X1.0");
        assert_eq!(xray_class(5.0e-9), "A0.5");
    }

    #[test]
    fn xray_class_never_rounds_across_a_decade() {
        assert_eq!(xray_class(9.99e-7), "C1.0");
        assert_eq!(xray_class(9.99e-6), "M1.0");
        assert_eq!(xray_class(9.99e-5), "X1.0");
        assert_eq!(xray_class(9.94e-6), "C9.9");
        assert_eq!(xray_class(1.0e-3), "X10.0");
    }

    #[test]
    fn haf_values_round_to_one_decimal_mhz() {
        let mut grid = test_grid(90, 90);
        grid.values[18 * 90 + 50] = 7.2_f32;
        let cell = nearest_cell(&grid, 52.2, 21.1).expect("nearest cell");
        assert!((cell.haf_mhz - 7.2).abs() < 1e-9);
        assert_eq!(round_haf(f64::from(7.2_f32)), 7.2);

        let bbox = Bbox {
            min_lon: 14.0,
            min_lat: 49.0,
            max_lon: 24.0,
            max_lat: 55.0,
        };
        grid.values[17 * 90 + 48] = 7.2_f32;
        let (features, _) = clip_grid(&grid, Some(bbox), 1);
        assert!((features[0].properties.haf_mhz - 7.2).abs() < 1e-9);
    }
}
