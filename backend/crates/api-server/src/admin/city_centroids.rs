//! Backfills `CITY`-precision centroids for city-only stations.
//!
//! This is the one-time companion to the ingest hook: it applies the same
//! pinned GeoNames lookup to existing rows that have no coordinate, are
//! `UNKNOWN`, and carry a non-empty `location_name`. It never rewrites a row
//! that already has a coordinate, skips unmatched/ambiguous city names, and is
//! idempotent because an updated row no longer matches the candidate filter.
//!
//! The canonical `station_row_hash` and the GeoNames provenance row are written
//! with the same helpers the ingestor uses, so a later re-ingest sees an
//! unchanged row.

use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, Polarization,
    SourceType, StationKind, StationStatus,
};
use core_models::geocode::{
    CityCentroidMeta, CityGeocoder, GEONAMES_DATASET, GEONAMES_FILE, GEONAMES_LICENSE,
    GEONAMES_SOURCE_URL,
};
use core_models::keys;
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use serde_json::json;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::ApiError;

/// Rows inspected and changed by one backfill pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CityCentroidBackfillCounts {
    /// Candidate rows with no coordinate, `UNKNOWN`, and a city name.
    pub candidates: u64,
    /// Rows that received a centroid (or would receive one in a dry run).
    pub updated: u64,
    /// Rows skipped because the city had no unique centroid.
    pub skipped: u64,
}

/// Applies the pinned city-centroid table to existing city-only stations.
///
/// `batch_size` bounds the number of candidate rows read per transaction.
/// `dry_run` performs the lookups and reports what would change without
/// writing.
pub async fn backfill_city_centroids(
    pool: &PgPool,
    dry_run: bool,
    batch_size: i64,
) -> Result<CityCentroidBackfillCounts, ApiError> {
    if batch_size <= 0 {
        return Err(ApiError::bad_request("batch size must be positive"));
    }

    let geocoder = load_city_geocoder(pool).await?;

    let mut counts = CityCentroidBackfillCounts::default();
    let mut cursor: Option<Uuid> = None;

    loop {
        let candidates: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM stations \
             WHERE location IS NULL \
               AND location_precision = 'UNKNOWN' \
               AND location_name IS NOT NULL \
               AND btrim(location_name) <> '' \
               AND ($1::uuid IS NULL OR id > $1::uuid) \
             ORDER BY id LIMIT $2",
        )
        .bind(cursor)
        .bind(batch_size)
        .fetch_all(pool)
        .await
        .map_err(db_error("reading candidate stations"))?;

        let Some(last) = candidates.last().copied() else {
            break;
        };
        cursor = Some(last);
        counts.candidates += candidates.len() as u64;

        if dry_run {
            for id in candidates {
                let station = load_station(pool, id).await?;
                if matches_city_centroid(&geocoder, station) {
                    counts.updated += 1;
                } else {
                    counts.skipped += 1;
                }
            }
            continue;
        }

        let mut tx = pool
            .begin()
            .await
            .map_err(db_error("starting the city centroid batch"))?;
        let mut batch_updated = 0_u64;
        let mut batch_skipped = 0_u64;

        for id in candidates {
            let mut station = load_station_tx(&mut tx, id).await?;
            if !geocoder.apply(&mut station) {
                batch_skipped += 1;
                continue;
            }

            let row_hash = keys::station_row_hash(&station);
            let location = station
                .location
                .expect("a geocoded station always has a location");
            let updated = sqlx::query(
                "UPDATE stations SET \
                     location = ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, \
                     location_precision = 'CITY', row_hash = $4 \
                 WHERE id = $1 \
                   AND location IS NULL \
                   AND location_precision = 'UNKNOWN'",
            )
            .bind(id)
            .bind(location.lon())
            .bind(location.lat())
            .bind(&row_hash)
            .execute(&mut *tx)
            .await
            .map_err(db_error("updating a city centroid station"))?;

            // A concurrent ingest may have supplied a coordinate after the
            // candidate read. The eligibility predicate makes that update a
            // no-op; do not attach provenance in that case.
            if updated.rows_affected() == 0 {
                batch_skipped += 1;
                continue;
            }

            write_city_source(&mut tx, id, &station, geocoder.meta()).await?;
            batch_updated += 1;
        }

        tx.commit()
            .await
            .map_err(db_error("committing the city centroid batch"))?;
        counts.updated += batch_updated;
        counts.skipped += batch_skipped;
    }

    Ok(counts)
}

async fn load_city_geocoder(pool: &PgPool) -> Result<CityGeocoder, ApiError> {
    let rows: Vec<(String, f64, f64)> =
        sqlx::query_as("SELECT normalized_name, lat, lon FROM city_centroid_unique")
            .fetch_all(pool)
            .await
            .map_err(db_error("loading city centroids"))?;

    if rows.is_empty() {
        return Ok(CityGeocoder::empty());
    }

    let metadata: Option<(String, String)> = sqlx::query_as(
        "SELECT source_version, attribution FROM city_centroids ORDER BY id LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(db_error("loading city centroid metadata"))?;

    let meta = match metadata {
        Some((source_version, attribution)) => CityCentroidMeta {
            source_version,
            source_url: GEONAMES_SOURCE_URL.to_string(),
            attribution,
        },
        None => CityCentroidMeta::pinned(),
    };

    Ok(CityGeocoder::from_unique_rows(rows, meta))
}

fn matches_city_centroid(geocoder: &CityGeocoder, mut station: StationDraft) -> bool {
    geocoder.apply(&mut station)
}

async fn write_city_source(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    station: &StationDraft,
    meta: &CityCentroidMeta,
) -> Result<(), ApiError> {
    let mut source = SourceDraft::new(
        station.source_type,
        json!({
            "city_centroid": {
                "name": station.location_name,
                "version": meta.source_version,
            }
        }),
    );
    source.source_record_id = None;
    source.source_dataset = Some(GEONAMES_DATASET.to_string());
    source.source_file = Some(GEONAMES_FILE.to_string());
    source.source_url = Some(meta.source_url.clone());
    source.source_license = Some(GEONAMES_LICENSE.to_string());

    let row_hash = keys::source_row_hash(&source);
    sqlx::query(
        "INSERT INTO station_sources \
         (station_id, source_type, source_record_id, source_dataset, source_file, \
          source_url, source_license, retrieved_at, raw, row_hash, occurrence_count) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         ON CONFLICT DO NOTHING",
    )
    .bind(station_id)
    .bind(source.source_type.as_str())
    .bind(&source.source_record_id)
    .bind(&source.source_dataset)
    .bind(&source.source_file)
    .bind(&source.source_url)
    .bind(&source.source_license)
    .bind(source.retrieved_at)
    .bind(&source.raw)
    .bind(row_hash)
    .bind(source.occurrence_count as i32)
    .execute(&mut **tx)
    .await
    .map_err(db_error("writing city centroid provenance"))?;

    Ok(())
}

#[derive(sqlx::FromRow)]
struct StationRow {
    source_type: String,
    source_record_id: Option<String>,
    permit_number: Option<String>,
    permit_status: Option<String>,
    operator_name: Option<String>,
    station_name: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    location_precision: String,
    teryt_code: Option<String>,
    coverage_radius_km: Option<f64>,
    point_b_lat: Option<f64>,
    point_b_lon: Option<f64>,
    link_group_key: Option<String>,
    link_length_km: Option<f64>,
    link_bearing_deg: Option<f64>,
    callsign: Option<String>,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    data_quality: String,
    occurrence_count: i32,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct ChannelRow {
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    bandwidth_hz: Option<i32>,
    emission_code: Option<String>,
    modulation: String,
    is_digital: Option<bool>,
    modulation_source: String,
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
    antenna_gain_db: Option<f64>,
    polarization: Option<String>,
    channel_role: String,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
}

const STATION_SQL: &str = "\
    SELECT s.source_type, s.source_record_id, s.permit_number, s.permit_status, \
           o.name AS operator_name, s.station_name, s.station_kind, s.network_type, \
           ST_Y(s.location::geometry)::float8 AS lat, \
           ST_X(s.location::geometry)::float8 AS lon, \
           s.location_name, s.location_precision::text AS location_precision, \
           s.teryt_code, s.coverage_radius_km::float8 AS coverage_radius_km, \
           ST_Y(s.point_b_location::geometry)::float8 AS point_b_lat, \
           ST_X(s.point_b_location::geometry)::float8 AS point_b_lon, \
           s.link_group_key::text AS link_group_key, \
           s.link_length_km::float8 AS link_length_km, \
           s.link_bearing_deg::float8 AS link_bearing_deg, s.callsign, \
           s.status::text AS status, s.valid_from, s.valid_to, \
           s.data_quality::text AS data_quality, s.occurrence_count, \
           s.source_dataset, s.source_file, s.source_url, s.source_license, \
           s.retrieved_at \
    FROM stations s LEFT JOIN operators o ON o.id = s.operator_id \
    WHERE s.id = $1";

const CHANNEL_SQL: &str = "\
    SELECT freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, modulation, \
           is_digital, modulation_source, erp_dbw::float8 AS erp_dbw, \
           erp_watts::float8 AS erp_watts, eirp_dbm::float8 AS eirp_dbm, \
           antenna_height_agl::float8 AS antenna_height_agl, \
           azimuth_deg::float8 AS azimuth_deg, \
           elevation_deg::float8 AS elevation_deg, \
           antenna_gain_db::float8 AS antenna_gain_db, polarization, \
           channel_role, status::text AS status, valid_from, valid_to \
    FROM station_channels WHERE station_id = $1 ORDER BY channel_key";

async fn load_station(pool: &PgPool, id: Uuid) -> Result<StationDraft, ApiError> {
    let row = sqlx::query(STATION_SQL)
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(db_error("loading a candidate station"))?;
    let channels = sqlx::query(CHANNEL_SQL)
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(db_error("loading candidate channels"))?;
    station_from_rows(&row, &channels)
}

async fn load_station_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<StationDraft, ApiError> {
    let row = sqlx::query(STATION_SQL)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error("loading a candidate station"))?;
    let channels = sqlx::query(CHANNEL_SQL)
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error("loading candidate channels"))?;
    station_from_rows(&row, &channels)
}

fn station_from_rows(
    row: &sqlx::postgres::PgRow,
    channels: &[sqlx::postgres::PgRow],
) -> Result<StationDraft, ApiError> {
    let station_row = StationRow::from_row(row).map_err(db_error("reading station fields"))?;

    let source_type = parse_enum::<SourceType>(&station_row.source_type, "source_type")?;
    let station_kind = parse_enum::<StationKind>(&station_row.station_kind, "station_kind")?;
    let mut station = StationDraft::new(source_type, station_kind);
    station.source_record_id = station_row.source_record_id;
    station.permit_number = station_row.permit_number;
    station.permit_status = station_row.permit_status;
    station.operator_name = station_row.operator_name;
    station.station_name = station_row.station_name;
    station.network_type = station_row.network_type;
    station.location = coordinate(station_row.lat, station_row.lon)?;
    station.location_name = station_row.location_name;
    station.location_precision =
        parse_enum::<LocationPrecision>(&station_row.location_precision, "location_precision")?;
    station.teryt_code = station_row.teryt_code;
    station.coverage_radius_km = station_row.coverage_radius_km;
    station.point_b_location = coordinate(station_row.point_b_lat, station_row.point_b_lon)?;
    station.link_group_key = station_row.link_group_key;
    station.link_length_km = station_row.link_length_km;
    station.link_bearing_deg = station_row.link_bearing_deg;
    station.callsign = station_row.callsign;
    station.status = parse_enum::<StationStatus>(&station_row.status, "status")?;
    station.valid_from = station_row.valid_from;
    station.valid_to = station_row.valid_to;
    station.data_quality = parse_enum::<DataQuality>(&station_row.data_quality, "data_quality")?;
    station.occurrence_count = u32::try_from(station_row.occurrence_count)
        .map_err(|_| ApiError::internal("city centroid backfill: invalid occurrence count"))?;
    station.source_dataset = station_row.source_dataset;
    station.source_file = station_row.source_file;
    station.source_url = station_row.source_url;
    station.source_license = station_row.source_license;
    station.retrieved_at = station_row.retrieved_at;

    for channel in channels {
        station.channels.push(channel_from_row(channel)?);
    }

    Ok(station)
}

fn channel_from_row(row: &sqlx::postgres::PgRow) -> Result<ChannelDraft, ApiError> {
    let channel_row = ChannelRow::from_row(row).map_err(db_error("reading channel fields"))?;
    let mut channel = ChannelDraft::new(channel_row.freq_tx_hz);
    channel.freq_rx_hz = channel_row.freq_rx_hz;
    channel.bandwidth_hz = channel_row.bandwidth_hz;
    channel.emission_code = channel_row.emission_code;
    channel.modulation = parse_enum::<Modulation>(&channel_row.modulation, "modulation")?;
    channel.is_digital = channel_row.is_digital;
    channel.modulation_source =
        parse_enum::<ModulationSource>(&channel_row.modulation_source, "modulation_source")?;
    channel.erp_dbw = channel_row.erp_dbw;
    channel.erp_watts = channel_row.erp_watts;
    channel.eirp_dbm = channel_row.eirp_dbm;
    channel.antenna_height_agl = channel_row.antenna_height_agl;
    channel.azimuth_deg = channel_row.azimuth_deg;
    channel.elevation_deg = channel_row.elevation_deg;
    channel.antenna_gain_db = channel_row.antenna_gain_db;
    channel.polarization = match channel_row.polarization {
        Some(value) => Some(parse_enum::<Polarization>(&value, "polarization")?),
        None => None,
    };
    channel.channel_role = parse_enum::<ChannelRole>(&channel_row.channel_role, "channel_role")?;
    channel.status = parse_enum::<StationStatus>(&channel_row.status, "status")?;
    channel.valid_from = channel_row.valid_from;
    channel.valid_to = channel_row.valid_to;
    Ok(channel)
}

fn coordinate(lat: Option<f64>, lon: Option<f64>) -> Result<Option<Coordinate>, ApiError> {
    match (lat, lon) {
        (Some(lat), Some(lon)) => Coordinate::new(lat, lon)
            .map(Some)
            .map_err(|error| ApiError::internal(format!("invalid coordinate: {error}"))),
        _ => Ok(None),
    }
}

fn parse_enum<T>(value: &str, field: &str) -> Result<T, ApiError>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    value.parse().map_err(|error| {
        ApiError::internal(format!(
            "city centroid backfill: invalid {field} value: {error}"
        ))
    })
}

fn db_error(context: &'static str) -> impl FnOnce(sqlx::Error) -> ApiError {
    move |error| {
        tracing::error!(%error, context, "city centroid backfill database error");
        ApiError::internal(format!("city centroid backfill failed while {context}"))
    }
}
