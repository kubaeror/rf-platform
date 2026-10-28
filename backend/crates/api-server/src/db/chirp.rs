//! CHIRP export queries.
//!
//! Current reads use the live `stations`/`station_channels` tables; `as_of`
//! reads use the latest state-history rows at or before the requested date.
//! Only transmit-capable channels are exported: `TX`, `LINK`, and `BROADCAST`
//! roles program a radio, while `RX` channels are receive-only.
//!
//! Rows are ordered by the resolved CHIRP name, then transmit frequency, then
//! channel key, with the station id as a final tie-breaker. `location` is
//! assigned sequentially after filtering and limiting.

use chrono::NaiveDate;
use rf_engine::chirp::{ChirpError, ChirpRow, chirp_csv};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::stations::Bbox;
use crate::error::ApiError;

/// A validated CHIRP export request.
#[derive(Debug, Clone)]
pub struct ChirpFilters {
    pub station_ids: Option<Vec<Uuid>>,
    pub bbox: Option<Bbox>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub as_of: Option<NaiveDate>,
    pub limit: i64,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub radius_km: Option<f64>,
    pub modulation: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
}

/// One station/channel pair before the CHIRP row is built.
#[derive(Debug, sqlx::FromRow)]
struct ChirpSourceRow {
    station_id: Uuid,
    station_name: Option<String>,
    callsign: Option<String>,
    source_type: String,
    location_name: Option<String>,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    modulation: String,
}

/// Render the filtered channel list as a CHIRP-compatible CSV document.
pub async fn export_csv(pool: &PgPool, filters: &ChirpFilters) -> Result<String, ApiError> {
    let station_ids = filters.station_ids.clone();
    let radius_m = filters.radius_km.map(|radius_km| radius_km * 1000.0);
    let (min_lon, min_lat, max_lon, max_lat) = match filters.bbox {
        Some(bbox) => (
            Some(bbox.min_lon),
            Some(bbox.min_lat),
            Some(bbox.max_lon),
            Some(bbox.max_lat),
        ),
        None => (None, None, None, None),
    };

    let rows = match filters.as_of {
        Some(as_of) => {
            sqlx::query_as::<_, ChirpSourceRow>(HISTORICAL_CHIRP_SQL)
                .bind(as_of)
                .bind(station_ids)
                .bind(min_lon)
                .bind(min_lat)
                .bind(max_lon)
                .bind(max_lat)
                .bind(filters.freq_min_hz)
                .bind(filters.freq_max_hz)
                .bind(filters.limit)
                .bind(filters.lat)
                .bind(filters.lon)
                .bind(radius_m)
                .bind(filters.modulation.as_deref())
                .bind(filters.status.as_deref())
                .bind(filters.source_type.as_deref())
                .fetch_all(pool)
                .await
        }
        None => {
            sqlx::query_as::<_, ChirpSourceRow>(CURRENT_CHIRP_SQL)
                .bind(station_ids)
                .bind(min_lon)
                .bind(min_lat)
                .bind(max_lon)
                .bind(max_lat)
                .bind(filters.freq_min_hz)
                .bind(filters.freq_max_hz)
                .bind(filters.limit)
                .bind(filters.lat)
                .bind(filters.lon)
                .bind(radius_m)
                .bind(filters.modulation.as_deref())
                .bind(filters.status.as_deref())
                .bind(filters.source_type.as_deref())
                .fetch_all(pool)
                .await
        }
    }
    .map_err(|error| {
        tracing::error!(%error, "chirp export query failed");
        ApiError::internal("chirp data unavailable")
    })?;

    let chirp_rows: Vec<ChirpRow> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| chirp_row(index, row))
        .collect();

    chirp_csv(&chirp_rows).map_err(csv_error)
}

fn csv_error(error: ChirpError) -> ApiError {
    tracing::error!(%error, "chirp csv rendering failed");
    ApiError::internal("chirp export unavailable")
}

fn chirp_row(index: usize, row: &ChirpSourceRow) -> ChirpRow {
    let (duplex, offset_hz) = duplex_and_offset(row.freq_tx_hz, row.freq_rx_hz);

    ChirpRow {
        location: u32::try_from(index + 1).unwrap_or(u32::MAX),
        name: resolved_name(row),
        frequency_hz: row.freq_tx_hz,
        duplex,
        offset_hz,
        mode: chirp_mode(&row.modulation).to_string(),
        comment: Some(format!(
            "{}; {}",
            row.source_type,
            row.location_name.as_deref().unwrap_or("")
        )),
    }
}

fn resolved_name(row: &ChirpSourceRow) -> String {
    non_blank(&row.station_name)
        .or_else(|| non_blank(&row.callsign))
        .map(str::to_string)
        .unwrap_or_else(|| format!("station-{}", &row.station_id.to_string()[..8]))
}

fn non_blank(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// CHIRP split direction and magnitude: a higher receive frequency is a
/// positive shift, a lower one is negative, and equal or absent is simplex.
fn duplex_and_offset(freq_tx_hz: i64, freq_rx_hz: Option<i64>) -> (Option<char>, Option<i64>) {
    match freq_rx_hz {
        Some(freq_rx_hz) if freq_rx_hz > freq_tx_hz => (Some('+'), Some(freq_rx_hz - freq_tx_hz)),
        Some(freq_rx_hz) if freq_rx_hz < freq_tx_hz => (Some('-'), Some(freq_tx_hz - freq_rx_hz)),
        _ => (None, None),
    }
}

/// Map a platform modulation to a CHIRP mode.
fn chirp_mode(modulation: &str) -> &'static str {
    match modulation.trim().to_ascii_uppercase().as_str() {
        "AM" => "AM",
        "FM" => "FM",
        "SSB" => "USB",
        _ => "FM",
    }
}

const CURRENT_CHIRP_SQL: &str = "\
    SELECT s.id AS station_id, s.station_name, s.callsign, s.source_type, s.location_name, \
           c.freq_tx_hz, c.freq_rx_hz, c.modulation \
    FROM stations s \
    JOIN station_channels c ON c.station_id = s.id \
    WHERE c.channel_role IN ('TX', 'LINK', 'BROADCAST') \
      AND ($1::uuid[] IS NULL OR s.id = ANY($1)) \
      AND ($2::float8 IS NULL OR ( \
          s.location IS NOT NULL AND ST_Intersects( \
              s.location::geometry, \
              ST_MakeEnvelope($2, $3, $4, $5, 4326) \
          ) \
      )) \
      AND ($6::bigint IS NULL OR c.freq_tx_hz >= $6) \
      AND ($7::bigint IS NULL OR c.freq_tx_hz <= $7) \
      AND ($9::float8 IS NULL OR ( \
          s.location IS NOT NULL AND ST_DWithin( \
              s.location, \
              ST_SetSRID(ST_MakePoint($10, $9), 4326)::geography, \
              $11 \
          ) \
      )) \
      AND ($12::text IS NULL OR c.modulation = $12) \
      AND ($13::text IS NULL OR c.status::text = $13) \
      AND ($14::text IS NULL OR s.source_type = $14) \
    ORDER BY \
        COALESCE( \
            NULLIF(btrim(s.station_name), ''), \
            NULLIF(btrim(s.callsign), ''), \
            'station-' || left(s.id::text, 8) \
        ) ASC, \
        c.freq_tx_hz ASC, c.channel_key ASC, s.id ASC \
    LIMIT $8";

const HISTORICAL_CHIRP_SQL: &str = "\
    SELECT s.station_id, s.station_name, s.callsign, s.source_type, s.location_name, \
           ch.freq_tx_hz, ch.freq_rx_hz, ch.modulation \
    FROM ( \
        SELECT DISTINCT ON (station_id) \
               station_id, station_name, callsign, source_type, location_name, location \
        FROM station_state_history \
        WHERE snapshot_date <= $1 \
        ORDER BY station_id, snapshot_date DESC, id DESC \
    ) s \
    JOIN LATERAL ( \
        SELECT DISTINCT ON (channel_key) \
               channel_key, freq_tx_hz, freq_rx_hz, modulation, status, channel_role \
        FROM station_channel_state_history c \
        WHERE c.station_id = s.station_id AND c.snapshot_date <= $1 \
        ORDER BY channel_key, snapshot_date DESC, id DESC \
    ) ch ON true \
    WHERE ch.channel_role IN ('TX', 'LINK', 'BROADCAST') \
      AND ($2::uuid[] IS NULL OR s.station_id = ANY($2)) \
      AND ($3::float8 IS NULL OR ( \
          s.location IS NOT NULL AND ST_Intersects( \
              s.location::geometry, \
              ST_MakeEnvelope($3, $4, $5, $6, 4326) \
          ) \
      )) \
      AND ($7::bigint IS NULL OR ch.freq_tx_hz >= $7) \
      AND ($8::bigint IS NULL OR ch.freq_tx_hz <= $8) \
      AND ($10::float8 IS NULL OR ( \
          s.location IS NOT NULL AND ST_DWithin( \
              s.location, \
              ST_SetSRID(ST_MakePoint($11, $10), 4326)::geography, \
              $12 \
          ) \
      )) \
      AND ($13::text IS NULL OR ch.modulation = $13) \
      AND ($14::text IS NULL OR ch.status::text = $14) \
      AND ($15::text IS NULL OR s.source_type = $15) \
    ORDER BY \
        COALESCE( \
            NULLIF(btrim(s.station_name), ''), \
            NULLIF(btrim(s.callsign), ''), \
            'station-' || left(s.station_id::text, 8) \
        ) ASC, \
        ch.freq_tx_hz ASC, ch.channel_key ASC, s.station_id ASC \
    LIMIT $9";

#[cfg(test)]
mod tests {
    use super::*;

    fn source(freq_tx_hz: i64, freq_rx_hz: Option<i64>) -> ChirpSourceRow {
        ChirpSourceRow {
            station_id: Uuid::parse_str("12345678-0000-0000-0000-000000000000").expect("uuid"),
            station_name: Some("Station".to_string()),
            callsign: None,
            source_type: "RRL".to_string(),
            location_name: Some("Warszawa".to_string()),
            freq_tx_hz,
            freq_rx_hz,
            modulation: "FM".to_string(),
        }
    }

    #[test]
    fn duplex_is_positive_when_rx_is_higher() {
        assert_eq!(
            duplex_and_offset(145_500_000, Some(145_600_000)),
            (Some('+'), Some(100_000))
        );
    }

    #[test]
    fn duplex_is_negative_when_rx_is_lower() {
        assert_eq!(
            duplex_and_offset(145_900_000, Some(145_300_000)),
            (Some('-'), Some(600_000))
        );
    }

    #[test]
    fn equal_or_absent_rx_is_simplex() {
        assert_eq!(duplex_and_offset(145_500_000, None), (None, None));
        assert_eq!(
            duplex_and_offset(145_500_000, Some(145_500_000)),
            (None, None)
        );
    }

    #[test]
    fn mode_mapping_is_case_insensitive() {
        assert_eq!(chirp_mode("AM"), "AM");
        assert_eq!(chirp_mode("am"), "AM");
        assert_eq!(chirp_mode("FM"), "FM");
        assert_eq!(chirp_mode("ssb"), "USB");
        assert_eq!(chirp_mode("DMR"), "FM");
        assert_eq!(chirp_mode("OFDM"), "FM");
    }

    #[test]
    fn name_prefers_station_name_then_callsign_then_id() {
        let mut row = source(145_500_000, None);
        assert_eq!(resolved_name(&row), "Station");

        row.station_name = None;
        row.callsign = Some("SP5XYZ".to_string());
        assert_eq!(resolved_name(&row), "SP5XYZ");

        row.callsign = None;
        assert_eq!(resolved_name(&row), "station-12345678");
    }

    #[test]
    fn comment_always_carries_source_type_and_location_name() {
        let mut row = source(145_500_000, None);
        let chirp = chirp_row(0, &row);
        assert_eq!(chirp.comment.as_deref(), Some("RRL; Warszawa"));
        assert_eq!(chirp.location, 1);

        row.location_name = None;
        let chirp = chirp_row(4, &row);
        assert_eq!(chirp.comment.as_deref(), Some("RRL; "));
        assert_eq!(chirp.location, 5);
    }
}
