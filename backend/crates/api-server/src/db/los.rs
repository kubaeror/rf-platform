//! Station-to-point line-of-sight query.
//!
//! One station channel is loaded from the live tables, or from the latest
//! state-history rows at or before `as_of`. The link budget is computed in Rust
//! with `rf_engine::propagation`, and the geometric visibility comes from the
//! same crate's smooth-earth Fresnel check.
//!
//! For a historical read, a `channel_key` is used directly, so a channel that
//! exists only in `station_channel_state_history` still resolves. A
//! `channel_id`-only request still needs a live `station_channels` row to map
//! the id to its key; without one the request is not found.
//!
//! Free-space path loss is undefined at zero distance. When the target sits
//! exactly on the station, the budget uses a one-metre floor while
//! `distance_km` still reports the true distance. This mirrors the scanner.

use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};
use rf_engine::propagation::{
    Receiver, classify_audibility, erp_dbw_to_eirp_dbm, fspl_db, geometric_los, received_power_dbm,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::ApiError;
use crate::models::LosResponse;

/// Minimum distance used by the link budget to avoid the `log10(0)`
/// singularity. `distance_km` in the response keeps the true value.
const MIN_LINK_DISTANCE_KM: f64 = 0.001;

/// A validated line-of-sight request.
#[derive(Debug, Clone)]
pub struct LosRequest {
    pub station_id: Uuid,
    pub channel_id: Option<i64>,
    pub channel_key: Option<String>,
    pub target: Coordinate,
    pub target_height_m: f64,
    pub receiver: Receiver,
    pub as_of: Option<NaiveDate>,
}

/// The station/channel fields the computation needs.
#[derive(Debug, sqlx::FromRow)]
struct LosSourceRow {
    channel_id: Option<i64>,
    lat: Option<f64>,
    lon: Option<f64>,
    freq_tx_hz: Option<i64>,
    eirp_dbm: Option<f64>,
    erp_dbw: Option<f64>,
    antenna_height_agl: Option<f64>,
}

/// Load the station and channel, then compute the link budget and geometry.
///
/// Returns 404 when the station or channel does not exist (at `as_of`), and
/// 422 when the loaded state cannot produce a result: no station location, no
/// transmit frequency, or no transmit power.
pub async fn los(pool: &PgPool, request: &LosRequest) -> Result<LosResponse, ApiError> {
    let row = fetch(pool, request)
        .await?
        .ok_or_else(|| ApiError::not_found("station or channel not found"))?;

    let (Some(lat), Some(lon)) = (row.lat, row.lon) else {
        return Err(ApiError::unprocessable("station has no location"));
    };
    let Some(freq_tx_hz) = row.freq_tx_hz else {
        return Err(ApiError::unprocessable("channel has no transmit frequency"));
    };
    let eirp_dbm = row
        .eirp_dbm
        .or_else(|| row.erp_dbw.map(erp_dbw_to_eirp_dbm))
        .ok_or_else(|| ApiError::unprocessable("channel has no transmit power"))?;

    let station = Coordinate::new(lat, lon)
        .map_err(|_| ApiError::unprocessable("station has an invalid location"))?;

    let distance_km = haversine_km(station, request.target);
    let bearing_deg = initial_bearing_deg(station, request.target);
    let link_distance_km = distance_km.max(MIN_LINK_DISTANCE_KM);
    let path_loss_db = fspl_db(link_distance_km, freq_tx_hz);
    let received_power_dbm =
        received_power_dbm(eirp_dbm, link_distance_km, freq_tx_hz, &request.receiver);
    let audibility =
        classify_audibility(received_power_dbm, request.receiver.sensitivity_dbm).into();

    let geometry = geometric_los(
        distance_km,
        freq_tx_hz,
        row.antenna_height_agl.unwrap_or(0.0),
        request.target_height_m,
    );

    Ok(LosResponse {
        station_id: request.station_id,
        channel_id: row.channel_id,
        distance_km,
        bearing_deg,
        eirp_dbm,
        path_loss_db,
        received_power_dbm,
        audibility,
        curvature_drop_m: geometry.curvature_drop_m,
        fresnel_radius_m: geometry.fresnel_radius_m,
        los_clear: geometry.clear,
    })
}

async fn fetch(pool: &PgPool, request: &LosRequest) -> Result<Option<LosSourceRow>, ApiError> {
    let result = match request.as_of {
        Some(as_of) => {
            sqlx::query_as::<_, LosSourceRow>(HISTORICAL_LOS_SQL)
                .bind(request.station_id)
                .bind(request.channel_id)
                .bind(request.channel_key.as_deref())
                .bind(as_of)
                .fetch_optional(pool)
                .await
        }
        None => {
            sqlx::query_as::<_, LosSourceRow>(CURRENT_LOS_SQL)
                .bind(request.station_id)
                .bind(request.channel_id)
                .bind(request.channel_key.as_deref())
                .fetch_optional(pool)
                .await
        }
    };

    result.map_err(|error| {
        tracing::error!(%error, "los query failed");
        ApiError::internal("los data unavailable")
    })
}

const CURRENT_LOS_SQL: &str = "\
    SELECT c.id AS channel_id, \
           ST_Y(s.location::geometry)::float8 AS lat, \
           ST_X(s.location::geometry)::float8 AS lon, \
           c.freq_tx_hz, \
           c.eirp_dbm::float8 AS eirp_dbm, \
           c.erp_dbw::float8 AS erp_dbw, \
           c.antenna_height_agl::float8 AS antenna_height_agl \
    FROM stations s \
    JOIN station_channels c ON c.station_id = s.id \
    WHERE s.id = $1 \
      AND (($2::bigint IS NOT NULL AND c.id = $2) \
           OR ($3::text IS NOT NULL AND c.channel_key = $3))";

const HISTORICAL_LOS_SQL: &str = "\
    WITH requested_key AS ( \
        SELECT c.channel_key::text AS channel_key \
        FROM station_channels c \
        WHERE c.station_id = $1 AND $2::bigint IS NOT NULL AND c.id = $2 \
        UNION ALL \
        SELECT $3::text WHERE $3::text IS NOT NULL \
        LIMIT 1 \
    ), \
    station_state AS ( \
        SELECT location FROM station_state_history \
        WHERE station_id = $1 AND snapshot_date <= $4 \
        ORDER BY snapshot_date DESC, id DESC LIMIT 1 \
    ), \
    channel_state AS ( \
        SELECT h.channel_key, h.freq_tx_hz, h.eirp_dbm, h.erp_dbw, h.antenna_height_agl \
        FROM station_channel_state_history h \
        WHERE h.station_id = $1 \
          AND h.channel_key = (SELECT channel_key FROM requested_key) \
          AND h.snapshot_date <= $4 \
        ORDER BY h.snapshot_date DESC, h.id DESC LIMIT 1 \
    ), \
    live_channel AS ( \
        SELECT id FROM station_channels \
        WHERE station_id = $1 AND channel_key = (SELECT channel_key FROM channel_state) \
    ) \
    SELECT lc.id AS channel_id, \
           ST_Y(st.location::geometry)::float8 AS lat, \
           ST_X(st.location::geometry)::float8 AS lon, \
           ch.freq_tx_hz, \
           ch.eirp_dbm::float8 AS eirp_dbm, \
           ch.erp_dbw::float8 AS erp_dbw, \
           ch.antenna_height_agl::float8 AS antenna_height_agl \
    FROM channel_state ch \
    CROSS JOIN station_state st \
    LEFT JOIN live_channel lc ON true";
