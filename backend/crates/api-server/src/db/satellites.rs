//! Phase C4 satellite and transponder read queries.
//!
//! The catalog is populated by the CelesTrak and SatNOGS workers. Frequency
//! search uses the generated `int8range` columns and their GiST indexes, and
//! only active, non-withdrawn transponders are considered.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{like_pattern, query_error};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{Page, SatelliteDetail, SatelliteSummary, TransponderSummary};

/// Statuses accepted by `GET /api/v1/satellites?status=`.
pub const SATELLITE_STATUSES: [&str; 5] = [
    "IN_ORBIT",
    "FUTURE",
    "RE_ENTERED",
    "LAUNCH_FAILED",
    "UNKNOWN",
];

/// Frequency-search directions accepted by the API.
pub const SATELLITE_DIRECTIONS: [&str; 3] = ["any", "uplink", "downlink"];

/// A detail response never returns more than this many transponders.
const TRANSPONDER_LIMIT: i64 = 500;

const SUMMARY_COLUMNS: &str = "\
    SELECT s.id, s.norad_cat_id, s.name, s.alt_names, s.status, s.categories, \
           s.tle_epoch, \
           CASE WHEN s.tle_epoch IS NULL THEN NULL \
                ELSE (EXTRACT(EPOCH FROM (now() - s.tle_epoch)) / 3600.0)::float8 \
           END AS tle_age_hours, \
           (SELECT count(*) FROM satellite_transponders t \
            WHERE t.satellite_id = s.id AND t.withdrawn_at IS NULL \
              AND t.status = 'active') AS active_transponder_count, \
           EXISTS (SELECT 1 FROM satellite_transponders t \
                   WHERE t.satellite_id = s.id AND t.withdrawn_at IS NULL \
                     AND t.status = 'active') AS has_transponders \
    FROM satellites s";

const DETAIL_COLUMNS: &str = "\
    SELECT s.id, s.norad_cat_id, s.name, s.alt_names, s.status, s.categories, \
           s.launched, s.decayed, s.operator, s.countries, s.website, \
           s.tle_epoch, \
           CASE WHEN s.tle_epoch IS NULL THEN NULL \
                ELSE (EXTRACT(EPOCH FROM (now() - s.tle_epoch)) / 3600.0)::float8 \
           END AS tle_age_hours, \
           s.tle_license, s.tle_attribution, s.metadata_license, \
           s.metadata_attribution \
    FROM satellites s";

const TRANSPONDER_COLUMNS: &str = "\
    SELECT id, description, transmitter_type, mode, mode_id, uplink_low_hz, \
           uplink_high_hz, downlink_low_hz, downlink_high_hz, baud, invert, \
           status, service, frequency_violation, unconfirmed, license, \
           attribution, citation, source_updated_at AS updated_at \
    FROM satellite_transponders \
    WHERE satellite_id = ";

/// Filters for `GET /api/v1/satellites`.
#[derive(Debug, Clone, Default)]
pub struct SatelliteFilters {
    pub q: Option<String>,
    pub categories: Vec<String>,
    pub status: Option<String>,
    pub norad_id: Option<i64>,
    pub freq_hz: Option<i64>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub direction: String,
    pub mode: Option<String>,
    pub has_transponders: Option<bool>,
}

impl SatelliteFilters {
    fn has_frequency(&self) -> bool {
        self.freq_hz.is_some() || self.freq_min_hz.is_some() || self.freq_max_hz.is_some()
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SatelliteSummaryRow {
    id: Uuid,
    norad_cat_id: i64,
    name: String,
    alt_names: Option<String>,
    status: String,
    categories: Vec<String>,
    tle_epoch: Option<DateTime<Utc>>,
    tle_age_hours: Option<f64>,
    active_transponder_count: i64,
    has_transponders: bool,
}

impl From<SatelliteSummaryRow> for SatelliteSummary {
    fn from(row: SatelliteSummaryRow) -> Self {
        Self {
            id: row.id,
            norad_cat_id: row.norad_cat_id,
            name: row.name,
            alt_names: row.alt_names,
            status: row.status,
            categories: row.categories,
            tle_epoch: row.tle_epoch,
            tle_age_hours: row.tle_age_hours,
            active_transponder_count: row.active_transponder_count,
            has_transponders: row.has_transponders,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SatelliteDetailRow {
    id: Uuid,
    norad_cat_id: i64,
    name: String,
    alt_names: Option<String>,
    status: String,
    categories: Vec<String>,
    launched: Option<NaiveDate>,
    decayed: Option<NaiveDate>,
    operator: Option<String>,
    countries: Option<String>,
    website: Option<String>,
    tle_epoch: Option<DateTime<Utc>>,
    tle_age_hours: Option<f64>,
    tle_license: Option<String>,
    tle_attribution: Option<String>,
    metadata_license: Option<String>,
    metadata_attribution: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct TransponderRow {
    id: Uuid,
    description: String,
    transmitter_type: String,
    mode: Option<String>,
    mode_id: Option<i32>,
    uplink_low_hz: Option<i64>,
    uplink_high_hz: Option<i64>,
    downlink_low_hz: Option<i64>,
    downlink_high_hz: Option<i64>,
    baud: Option<f64>,
    invert: bool,
    status: String,
    service: Option<String>,
    frequency_violation: bool,
    unconfirmed: bool,
    license: String,
    attribution: String,
    citation: Option<String>,
    updated_at: Option<DateTime<Utc>>,
}

impl From<TransponderRow> for TransponderSummary {
    fn from(row: TransponderRow) -> Self {
        Self {
            id: row.id,
            description: row.description,
            transmitter_type: row.transmitter_type,
            mode: row.mode,
            mode_id: row.mode_id,
            uplink_low_hz: row.uplink_low_hz,
            uplink_high_hz: row.uplink_high_hz,
            downlink_low_hz: row.downlink_low_hz,
            downlink_high_hz: row.downlink_high_hz,
            baud: row.baud,
            invert: row.invert,
            status: row.status,
            service: row.service,
            frequency_violation: row.frequency_violation,
            unconfirmed: row.unconfirmed,
            license: row.license,
            attribution: row.attribution,
            citation: row.citation,
            updated_at: row.updated_at,
        }
    }
}

/// Lists satellites ordered by name and NORAD ID. Every filter is combined
/// with AND; `category` may contain several comma-separated memberships and
/// matches when any of them is present.
pub async fn list_satellites(
    pool: &PgPool,
    filters: &SatelliteFilters,
    page: Pagination,
) -> Result<Page<SatelliteSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SUMMARY_COLUMNS);
    query.push(" WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY s.name ASC, s.norad_cat_id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<SatelliteSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "satellite list",
                "satellite list failed",
                "satellites unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM satellites s");
    count.push(" WHERE TRUE");
    push_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "satellite count",
                "satellite count failed",
                "satellites unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(SatelliteSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetches one satellite by NORAD ID with up to 500 current transponders.
pub async fn get_satellite(
    pool: &PgPool,
    norad_id: i64,
) -> Result<Option<SatelliteDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(DETAIL_COLUMNS);
    query.push(" WHERE s.norad_cat_id = ");
    query.push_bind(norad_id);

    let satellite = query
        .build_query_as::<SatelliteDetailRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "satellite detail",
                "satellite detail failed",
                "satellite unavailable",
                error,
            )
        })?;

    let Some(satellite) = satellite else {
        return Ok(None);
    };

    let mut transponders_query = QueryBuilder::<Postgres>::new(TRANSPONDER_COLUMNS);
    transponders_query.push_bind(satellite.id);
    transponders_query.push(
        " AND withdrawn_at IS NULL \
         ORDER BY CASE WHEN status = 'active' THEN 0 ELSE 1 END, \
                  downlink_low_hz ASC NULLS LAST, description ASC LIMIT ",
    );
    transponders_query.push_bind(TRANSPONDER_LIMIT);

    let transponders = transponders_query
        .build_query_as::<TransponderRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "satellite transponders",
                "satellite transponder list failed",
                "satellite unavailable",
                error,
            )
        })?;

    Ok(Some(SatelliteDetail {
        id: satellite.id,
        norad_cat_id: satellite.norad_cat_id,
        name: satellite.name,
        alt_names: satellite.alt_names,
        status: satellite.status,
        categories: satellite.categories,
        launched: satellite.launched,
        decayed: satellite.decayed,
        operator: satellite.operator,
        countries: satellite.countries,
        website: satellite.website,
        tle_epoch: satellite.tle_epoch,
        tle_age_hours: satellite.tle_age_hours,
        tle_license: satellite.tle_license,
        tle_attribution: satellite.tle_attribution,
        metadata_license: satellite.metadata_license,
        metadata_attribution: satellite.metadata_attribution,
        transponders: transponders
            .into_iter()
            .map(TransponderSummary::from)
            .collect(),
    }))
}

fn push_filters(query: &mut QueryBuilder<Postgres>, filters: &SatelliteFilters) {
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (s.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(s.alt_names, '') ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\' OR s.norad_cat_id::text = ");
        query.push_bind(filters.q.clone().unwrap_or_default());
        query.push(")");
    }
    if !filters.categories.is_empty() {
        query.push(" AND s.categories && ");
        query.push_bind(filters.categories.clone());
    }
    if let Some(status) = &filters.status {
        query.push(" AND s.status = ");
        query.push_bind(status);
    }
    if let Some(norad_id) = filters.norad_id {
        query.push(" AND s.norad_cat_id = ");
        query.push_bind(norad_id);
    }

    let needs_transponder =
        filters.has_frequency() || filters.mode.is_some() || filters.has_transponders.is_some();
    if needs_transponder {
        query.push(" AND ");
        if filters.has_transponders == Some(false) {
            query.push("NOT ");
        }
        query.push(
            "EXISTS (SELECT 1 FROM satellite_transponders t \
             WHERE t.satellite_id = s.id AND t.withdrawn_at IS NULL \
               AND t.status = 'active'",
        );
        if filters.has_frequency() {
            query.push(" AND (");
            let mut first = true;
            if filters.direction != "uplink" {
                if !first {
                    query.push(" OR ");
                }
                first = false;
                push_frequency_overlap(query, "t.downlink_range", filters);
            }
            if filters.direction != "downlink" {
                if !first {
                    query.push(" OR ");
                }
                push_frequency_overlap(query, "t.uplink_range", filters);
            }
            query.push(")");
        }
        if let Some(mode) = &filters.mode {
            query.push(" AND lower(t.mode) = lower(");
            query.push_bind(mode);
            query.push(")");
        }
        query.push(")");
    }
}

fn push_frequency_overlap(
    query: &mut QueryBuilder<Postgres>,
    column: &'static str,
    filters: &SatelliteFilters,
) {
    if let Some(freq) = filters.freq_hz {
        query.push(column).push(" @> ").push_bind(freq);
    } else if let (Some(min), Some(max)) = (filters.freq_min_hz, filters.freq_max_hz) {
        query.push(column).push(" && int8range(");
        query.push_bind(min);
        query.push(", ");
        query.push_bind(max);
        query.push(", '[]')");
    } else if let Some(min) = filters.freq_min_hz {
        query.push(column).push(" && int8range(");
        query.push_bind(min);
        query.push(", NULL, '[)')");
    } else if let Some(max) = filters.freq_max_hz {
        query.push(column).push(" && int8range(NULL, ");
        query.push_bind(max);
        query.push(", '[]')");
    }
}
