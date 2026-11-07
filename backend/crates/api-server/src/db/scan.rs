//! Channel-centric scanner queries.
//!
//! The database selects candidate `(station, channel)` pairs inside the scan
//! radius, applying the SQL-side filters, and the link budget is computed in
//! Rust with `rf_engine::propagation` and `core_models::geo`. At most
//! [`CANDIDATE_LIMIT`] rows are fetched; sorting and pagination happen after
//! the link budget is known.
//!
//! A channel with neither `eirp_dbm` nor `erp_dbw` has no transmit power to
//! budget, so it is not a scan candidate and is excluded by the SQL predicate.

use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};
use rf_engine::propagation::{
    Receiver, classify_audibility, erp_dbw_to_eirp_dbm, fspl_db, received_power_dbm,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{ChannelSummary, GeoPoint, Page, ScanItem, StationSummary};

/// Hard cap on candidate rows fetched before sorting and pagination.
pub const CANDIDATE_LIMIT: i64 = 5000;

/// Free-space path loss is undefined at zero distance. A receiver placed
/// exactly on the antenna is budgeted as one metre away, while `distance_km`
/// still reports the true distance.
const MIN_LINK_DISTANCE_KM: f64 = 0.001;

/// A validated scanner request.
#[derive(Debug, Clone)]
pub struct ScanFilters {
    pub lat: f64,
    pub lon: f64,
    pub radius_km: f64,
    pub freq_min_hz: i64,
    pub freq_max_hz: i64,
    pub modulation: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub as_of: Option<NaiveDate>,
}

/// A candidate row before the link budget is computed.
#[derive(Debug, sqlx::FromRow)]
struct CandidateRow {
    // Station state.
    id: Uuid,
    station_name: Option<String>,
    callsign: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    source_type: String,
    status: String,
    lat: f64,
    lon: f64,
    location_name: Option<String>,
    location_precision: String,
    station_valid_to: Option<NaiveDate>,
    data_quality: String,
    // Channel state.
    channel_key: String,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    bandwidth_hz: Option<i32>,
    emission_code: Option<String>,
    modulation: String,
    is_digital: Option<bool>,
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
    antenna_gain_db: Option<f64>,
    polarization: Option<String>,
    channel_role: String,
    channel_status: String,
    channel_valid_from: Option<NaiveDate>,
    channel_valid_to: Option<NaiveDate>,
}

impl CandidateRow {
    fn into_scan_item(self, receiver_coord: Coordinate, receiver: &Receiver) -> Option<ScanItem> {
        // The SQL predicate already excludes channels without transmit power;
        // keep this check so a future query change cannot panic or fabricate a
        // link budget.
        let eirp_dbm = self
            .eirp_dbm
            .or_else(|| self.erp_dbw.map(erp_dbw_to_eirp_dbm))?;

        let station_coord = match Coordinate::new(self.lat, self.lon) {
            Ok(coordinate) => coordinate,
            Err(error) => {
                tracing::warn!(station_id = %self.id, %error, "skipping invalid station coordinate");
                return None;
            }
        };

        let distance_km = haversine_km(station_coord, receiver_coord);
        let bearing_deg = initial_bearing_deg(station_coord, receiver_coord);
        let link_distance_km = distance_km.max(MIN_LINK_DISTANCE_KM);
        let path_loss_db = fspl_db(link_distance_km, self.freq_tx_hz);
        let received_power_dbm =
            received_power_dbm(eirp_dbm, link_distance_km, self.freq_tx_hz, receiver);
        let audibility = classify_audibility(received_power_dbm, receiver.sensitivity_dbm).into();

        Some(ScanItem {
            station: StationSummary {
                id: self.id,
                station_name: self.station_name,
                callsign: self.callsign,
                station_kind: self.station_kind,
                network_type: self.network_type,
                source_type: self.source_type,
                status: self.status,
                location: Some(GeoPoint {
                    lat: self.lat,
                    lon: self.lon,
                }),
                location_name: self.location_name,
                location_precision: self.location_precision,
                valid_to: self.station_valid_to,
                data_quality: self.data_quality,
            },
            channel: ChannelSummary {
                channel_key: self.channel_key,
                freq_tx_hz: self.freq_tx_hz,
                freq_rx_hz: self.freq_rx_hz,
                bandwidth_hz: self.bandwidth_hz,
                emission_code: self.emission_code,
                modulation: self.modulation,
                is_digital: self.is_digital,
                erp_dbw: self.erp_dbw,
                erp_watts: self.erp_watts,
                eirp_dbm: self.eirp_dbm,
                antenna_height_agl: self.antenna_height_agl,
                azimuth_deg: self.azimuth_deg,
                elevation_deg: self.elevation_deg,
                antenna_gain_db: self.antenna_gain_db,
                polarization: self.polarization,
                channel_role: self.channel_role,
                status: self.channel_status,
                valid_from: self.channel_valid_from,
                valid_to: self.channel_valid_to,
            },
            distance_km,
            bearing_deg,
            eirp_dbm,
            path_loss_db,
            received_power_dbm,
            audibility,
        })
    }
}

/// Fetch candidate channels, compute their link budgets, and return the
/// requested page sorted by strongest signal first.
pub async fn scan(
    pool: &PgPool,
    filters: &ScanFilters,
    receiver: Receiver,
    page: Pagination,
) -> Result<Page<ScanItem>, ApiError> {
    let rows = fetch_candidates(pool, filters).await?;
    let receiver_coord = Coordinate::new(filters.lat, filters.lon)
        .map_err(|_| ApiError::internal("invalid scan coordinate"))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(item) = row.into_scan_item(receiver_coord, &receiver) {
            items.push(item);
        }
    }

    // `total` is the candidate count before pagination.
    let total = i64::try_from(items.len()).unwrap_or(i64::MAX);
    items.sort_by(compare_scan_items);

    let offset = usize::try_from(page.offset).unwrap_or(usize::MAX);
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let items = items.into_iter().skip(offset).take(limit).collect();

    Ok(Page {
        items,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn compare_scan_items(a: &ScanItem, b: &ScanItem) -> std::cmp::Ordering {
    b.received_power_dbm
        .total_cmp(&a.received_power_dbm)
        .then_with(|| a.distance_km.total_cmp(&b.distance_km))
        .then_with(|| station_name(a).cmp(station_name(b)))
        .then_with(|| a.station.id.cmp(&b.station.id))
        .then_with(|| a.channel.channel_key.cmp(&b.channel.channel_key))
}

fn station_name(item: &ScanItem) -> &str {
    item.station.station_name.as_deref().unwrap_or("")
}

async fn fetch_candidates(
    pool: &PgPool,
    filters: &ScanFilters,
) -> Result<Vec<CandidateRow>, ApiError> {
    let radius_m = filters.radius_km * 1000.0;
    let result = match filters.as_of {
        Some(as_of) => {
            sqlx::query_as::<_, CandidateRow>(HISTORICAL_SCAN_SQL)
                .bind(as_of)
                .bind(filters.lon)
                .bind(filters.lat)
                .bind(radius_m)
                .bind(filters.freq_min_hz)
                .bind(filters.freq_max_hz)
                .bind(filters.modulation.as_deref())
                .bind(filters.status.as_deref())
                .bind(filters.source_type.as_deref())
                .fetch_all(pool)
                .await
        }
        None => {
            sqlx::query_as::<_, CandidateRow>(CURRENT_SCAN_SQL)
                .bind(filters.lon)
                .bind(filters.lat)
                .bind(radius_m)
                .bind(filters.freq_min_hz)
                .bind(filters.freq_max_hz)
                .bind(filters.modulation.as_deref())
                .bind(filters.status.as_deref())
                .bind(filters.source_type.as_deref())
                .fetch_all(pool)
                .await
        }
    };

    result.map_err(|error| {
        tracing::error!(%error, "scan query failed");
        ApiError::internal("scan data unavailable")
    })
}

const CURRENT_SCAN_SQL: &str = "\
    SELECT s.id, \
           s.station_name, s.callsign, s.station_kind, s.network_type, s.source_type, \
           s.status::text AS status, \
           ST_Y(s.location::geometry)::float8 AS lat, \
           ST_X(s.location::geometry)::float8 AS lon, \
           s.location_name, s.location_precision::text AS location_precision, \
           s.valid_to AS station_valid_to, s.data_quality::text AS data_quality, \
           c.channel_key::text AS channel_key, c.freq_tx_hz, c.freq_rx_hz, \
           c.bandwidth_hz, c.emission_code, c.modulation, c.is_digital, \
           c.erp_dbw::float8 AS erp_dbw, c.erp_watts::float8 AS erp_watts, \
           c.eirp_dbm::float8 AS eirp_dbm, \
           c.antenna_height_agl::float8 AS antenna_height_agl, \
           c.azimuth_deg::float8 AS azimuth_deg, \
           c.elevation_deg::float8 AS elevation_deg, \
           c.antenna_gain_db::float8 AS antenna_gain_db, \
           c.polarization, c.channel_role, c.status::text AS channel_status, \
           c.valid_from AS channel_valid_from, c.valid_to AS channel_valid_to \
    FROM stations s \
    JOIN station_channels c ON c.station_id = s.id \
    WHERE s.location IS NOT NULL \
      AND ST_DWithin( \
          s.location, \
          ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography, \
          $3 \
      ) \
      AND c.freq_tx_hz >= $4 \
      AND c.freq_tx_hz <= $5 \
      AND (c.eirp_dbm IS NOT NULL OR c.erp_dbw IS NOT NULL) \
      AND ($6::text IS NULL OR c.modulation = $6) \
      AND ($7::text IS NULL OR c.status::text = $7) \
      AND ($8::text IS NULL OR s.source_type = $8) \
    ORDER BY s.id, c.channel_key \
    LIMIT 5000";

// Historical scans read state history alone. The candidate prefilter uses the
// history location GiST index, and the latest station/channel state at or
// before `$1` is then selected per candidate. A station deleted from live
// therefore remains visible in a historical scan by design (decision G1).
const HISTORICAL_SCAN_SQL: &str = "\
    WITH candidates AS ( \
        SELECT DISTINCT h.station_id \
        FROM station_state_history h \
        WHERE h.snapshot_date <= $1 \
          AND h.location IS NOT NULL \
          AND ST_DWithin( \
              h.location, \
              ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, \
              $4 \
          ) \
    ), \
    latest_station AS ( \
        SELECT DISTINCT ON (h.station_id) \
               h.station_id AS id, h.station_name, h.callsign, h.station_kind, \
               h.network_type, h.source_type, h.status::text AS status, h.location, \
               h.location_name, h.location_precision::text AS location_precision, \
               h.valid_to, h.data_quality::text AS data_quality \
        FROM station_state_history h \
        JOIN candidates c ON c.station_id = h.station_id \
        WHERE h.snapshot_date <= $1 \
        ORDER BY h.station_id, h.snapshot_date DESC, h.id DESC \
    ), \
    latest_channel AS ( \
        SELECT DISTINCT ON (h.station_id, h.channel_key) \
               h.station_id, h.channel_key, h.freq_tx_hz, h.freq_rx_hz, \
               h.bandwidth_hz, h.emission_code, h.modulation, h.is_digital, \
               h.erp_dbw, h.erp_watts, h.eirp_dbm, h.antenna_height_agl, \
               h.azimuth_deg, h.elevation_deg, h.antenna_gain_db, h.polarization, \
               h.channel_role, h.status::text AS channel_status, \
               h.valid_from AS channel_valid_from, h.valid_to AS channel_valid_to \
        FROM station_channel_state_history h \
        JOIN candidates c ON c.station_id = h.station_id \
        WHERE h.snapshot_date <= $1 \
        ORDER BY h.station_id, h.channel_key, h.snapshot_date DESC, h.id DESC \
    ) \
    SELECT st.id, st.station_name, st.callsign, st.station_kind, st.network_type, \
           st.source_type, st.status, \
           ST_Y(st.location::geometry)::float8 AS lat, \
           ST_X(st.location::geometry)::float8 AS lon, \
           st.location_name, st.location_precision, \
           st.valid_to AS station_valid_to, st.data_quality, \
           ch.channel_key::text AS channel_key, ch.freq_tx_hz, ch.freq_rx_hz, \
           ch.bandwidth_hz, ch.emission_code, ch.modulation, ch.is_digital, \
           ch.erp_dbw::float8 AS erp_dbw, ch.erp_watts::float8 AS erp_watts, \
           ch.eirp_dbm::float8 AS eirp_dbm, \
           ch.antenna_height_agl::float8 AS antenna_height_agl, \
           ch.azimuth_deg::float8 AS azimuth_deg, \
           ch.elevation_deg::float8 AS elevation_deg, \
           ch.antenna_gain_db::float8 AS antenna_gain_db, \
           ch.polarization, ch.channel_role, ch.channel_status, \
           ch.channel_valid_from, ch.channel_valid_to \
    FROM latest_station st \
    JOIN latest_channel ch ON ch.station_id = st.id \
    WHERE st.location IS NOT NULL \
      AND ST_DWithin( \
          st.location, \
          ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, \
          $4 \
      ) \
      AND ch.freq_tx_hz >= $5 \
      AND ch.freq_tx_hz <= $6 \
      AND (ch.eirp_dbm IS NOT NULL OR ch.erp_dbw IS NOT NULL) \
      AND ($7::text IS NULL OR ch.modulation = $7) \
      AND ($8::text IS NULL OR ch.channel_status = $8) \
      AND ($9::text IS NULL OR st.source_type = $9) \
    ORDER BY st.id, ch.channel_key \
    LIMIT 5000";
