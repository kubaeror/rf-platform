//! Phase C10a GIOŚ air-quality read queries.
//!
//! One source (`GIOS`) feeds `env_stations` and `env_current`. Rows are only
//! visible while the source is enabled and licence-approved, matching the
//! aviation and LoRaWAN pending gates. The API never selects the internal
//! `raw` columns, and a station without an overall AQI still lists with null
//! AQI fields rather than disappearing.
//!
//! Staleness uses the source's `stale_after_secs` (three hours for GIOŚ) and
//! the latest stored AQI observation time. A station with no AQI row is stale.

use chrono::{DateTime, Duration, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{like_pattern, query_error};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    EnvironmentCurrent, EnvironmentSource, EnvironmentStation, EnvironmentStationDetail,
    EnvironmentSummary, Page,
};

/// Filters for `GET /api/v1/environment/air-quality/stations`.
#[derive(Debug, Clone, Default)]
pub struct AirQualityStationFilters {
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
    pub aqi: Option<f64>,
}

/// The only source this API reads.
pub const SOURCE_KEY: &str = "GIOS";

/// Fallback freshness window if the source row has no override.
const DEFAULT_STALE_AFTER_SECS: i64 = 10_800;

const STATION_COLUMNS: &str = "\
    SELECT s.id, s.source_key, s.external_id, s.name, s.city, s.voivodeship, \
           ST_Y(s.location::geometry) AS lat, ST_X(s.location::geometry) AS lon, \
           s.location_precision, s.license, s.attribution, \
           c.value AS aqi, c.detail->>'category' AS category, \
           CASE WHEN c.value IS NOT NULL THEN c.observed_at END AS aqi_observed_at ";

const STATION_FROM: &str = "\
    FROM env_stations s \
    JOIN source_catalog sc ON sc.key = s.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    LEFT JOIN env_current c ON c.station_id = s.id AND c.variable = 'aqi' \
    WHERE s.source_key = 'GIOS' AND s.station_kind = 'AIR_QUALITY'";

const SUMMARY_STATS: &str = "\
    SELECT count(*) AS station_count, \
           count(c.value) AS station_with_aqi_count, \
           max(c.value) AS worst_aqi, \
           avg(c.value) AS mean_aqi, \
           max(c.observed_at) FILTER (WHERE c.value IS NOT NULL) AS as_of \
    FROM env_stations s \
    JOIN source_catalog sc ON sc.key = s.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    LEFT JOIN env_current c ON c.station_id = s.id AND c.variable = 'aqi' \
    WHERE s.source_key = 'GIOS' AND s.station_kind = 'AIR_QUALITY'";

const SUMMARY_WORST_CATEGORY: &str = "\
    SELECT c.detail->>'category' \
    FROM env_stations s \
    JOIN source_catalog sc ON sc.key = s.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    JOIN env_current c ON c.station_id = s.id AND c.variable = 'aqi' \
    WHERE s.source_key = 'GIOS' AND s.station_kind = 'AIR_QUALITY' \
      AND c.value IS NOT NULL \
    ORDER BY c.value DESC, s.id \
    LIMIT 1";

const CURRENT_VARIABLES: &str = "\
    SELECT variable, value, unit, observed_at, fetched_at, quality, \
           detail->>'category' AS category, detail->>'critical' AS critical \
    FROM env_current \
    WHERE station_id = $1 \
    ORDER BY (variable = 'aqi') DESC, variable";

#[derive(Debug, sqlx::FromRow)]
struct StationRow {
    id: Uuid,
    source_key: String,
    external_id: String,
    name: String,
    city: Option<String>,
    voivodeship: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_precision: String,
    license: Option<String>,
    attribution: Option<String>,
    aqi: Option<f64>,
    category: Option<String>,
    aqi_observed_at: Option<DateTime<Utc>>,
}

impl StationRow {
    fn into_station(self, now: DateTime<Utc>, stale_after: Duration) -> EnvironmentStation {
        let stale = self
            .aqi_observed_at
            .is_none_or(|observed_at| now.signed_duration_since(observed_at) > stale_after);

        EnvironmentStation {
            id: self.id,
            source_key: self.source_key,
            external_id: self.external_id,
            name: self.name,
            city: self.city,
            voivodeship: self.voivodeship,
            lat: self.lat,
            lon: self.lon,
            location_precision: self.location_precision,
            license: self.license,
            attribution: self.attribution,
            aqi: self.aqi,
            category: self.category,
            observed_at: self.aqi_observed_at,
            stale,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct CurrentRow {
    variable: String,
    value: Option<f64>,
    unit: String,
    observed_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
    quality: String,
    category: Option<String>,
    critical: Option<String>,
}

impl From<CurrentRow> for EnvironmentCurrent {
    fn from(row: CurrentRow) -> Self {
        Self {
            variable: row.variable,
            value: row.value,
            unit: row.unit,
            observed_at: row.observed_at,
            fetched_at: row.fetched_at,
            quality: row.quality,
            category: row.category,
            critical: row.critical,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct StatsRow {
    station_count: i64,
    station_with_aqi_count: i64,
    worst_aqi: Option<f64>,
    mean_aqi: Option<f64>,
    as_of: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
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

impl SourceRow {
    fn stale_after(&self) -> Duration {
        Duration::seconds(i64::from(
            self.stale_after_secs
                .unwrap_or(DEFAULT_STALE_AFTER_SECS as i32),
        ))
    }

    fn into_source(self, now: DateTime<Utc>) -> EnvironmentSource {
        let stale = self.last_success_at.is_none_or(|last_success_at| {
            now.signed_duration_since(last_success_at) > self.stale_after()
        });

        EnvironmentSource {
            key: self.key,
            name: self.name,
            license: self.license,
            attribution: self.attribution,
            terms_url: self.terms_url,
            data_freshness: self.data_freshness,
            enabled: self.enabled,
            license_status: self.license_status,
            refresh_interval_secs: self.refresh_interval_secs,
            stale_after_secs: self.stale_after_secs,
            last_success_at: self.last_success_at,
            last_attempt_at: self.last_attempt_at,
            last_error: self.last_error,
            stale,
        }
    }
}

/// Aggregate station count, worst/mean AQI, latest observation time, and
/// source metadata. A disabled or pending source yields an empty summary.
pub async fn summary(pool: &PgPool) -> Result<EnvironmentSummary, ApiError> {
    let now = Utc::now();
    let source_row = load_source(pool).await?;
    let stale_after = source_row.as_ref().map_or(
        Duration::seconds(DEFAULT_STALE_AFTER_SECS),
        SourceRow::stale_after,
    );

    let stats = sqlx::query_as::<_, StatsRow>(SUMMARY_STATS)
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "air quality summary",
                "air quality summary query failed",
                "air quality data unavailable",
                error,
            )
        })?;

    let worst_category = if stats.worst_aqi.is_some() {
        sqlx::query_scalar::<_, Option<String>>(SUMMARY_WORST_CATEGORY)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                query_error(
                    "air quality worst category",
                    "air quality worst category query failed",
                    "air quality data unavailable",
                    error,
                )
            })?
            .flatten()
    } else {
        None
    };

    let stale = stats
        .as_of
        .is_none_or(|as_of| now.signed_duration_since(as_of) > stale_after);
    let mean_aqi = stats.mean_aqi.map(|value| (value * 100.0).round() / 100.0);

    Ok(EnvironmentSummary {
        source_key: SOURCE_KEY.to_string(),
        generated_at: now,
        station_count: stats.station_count,
        station_with_aqi_count: stats.station_with_aqi_count,
        worst_aqi: stats.worst_aqi,
        worst_category,
        mean_aqi,
        as_of: stats.as_of,
        stale,
        source: source_row.map(|row| row.into_source(now)),
    })
}

/// Lists visible stations ordered by lower(name) and id for stable pagination.
pub async fn list_stations(
    pool: &PgPool,
    filters: &AirQualityStationFilters,
    page: Pagination,
) -> Result<Page<EnvironmentStation>, ApiError> {
    let now = Utc::now();
    let source_row = load_source(pool).await?;
    let stale_after = source_row.as_ref().map_or(
        Duration::seconds(DEFAULT_STALE_AFTER_SECS),
        SourceRow::stale_after,
    );

    let mut query = QueryBuilder::<Postgres>::new(STATION_COLUMNS);
    query.push(STATION_FROM);
    push_station_filters(&mut query, filters);
    query.push(" ORDER BY lower(s.name), s.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<StationRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "air quality station list",
                "air quality station list query failed",
                "air quality data unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*)");
    count.push(STATION_FROM);
    push_station_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "air quality station count",
                "air quality station count query failed",
                "air quality data unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows
            .into_iter()
            .map(|row| row.into_station(now, stale_after))
            .collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetches one visible station and every current variable/sub-index.
pub async fn get_station(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<EnvironmentStationDetail>, ApiError> {
    let now = Utc::now();
    let source_row = load_source(pool).await?;
    let stale_after = source_row.as_ref().map_or(
        Duration::seconds(DEFAULT_STALE_AFTER_SECS),
        SourceRow::stale_after,
    );

    let mut query = QueryBuilder::<Postgres>::new(STATION_COLUMNS);
    query.push(STATION_FROM);
    query.push(" AND s.id = ");
    query.push_bind(id);

    let station = query
        .build_query_as::<StationRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "air quality station detail",
                "air quality station detail query failed",
                "air quality data unavailable",
                error,
            )
        })?;

    let Some(station) = station else {
        return Ok(None);
    };

    let current = sqlx::query_as::<_, CurrentRow>(CURRENT_VARIABLES)
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "air quality station current variables",
                "air quality station current query failed",
                "air quality data unavailable",
                error,
            )
        })?;

    Ok(Some(EnvironmentStationDetail {
        station: station.into_station(now, stale_after),
        current: current.into_iter().map(EnvironmentCurrent::from).collect(),
    }))
}

async fn load_source(pool: &PgPool) -> Result<Option<SourceRow>, ApiError> {
    sqlx::query_as::<_, SourceRow>(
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
            "air quality source",
            "air quality source query failed",
            "air quality data unavailable",
            error,
        )
    })
}

fn push_station_filters(query: &mut QueryBuilder<Postgres>, filters: &AirQualityStationFilters) {
    if let Some(aqi) = filters.aqi {
        query.push(" AND c.value = ");
        query.push_bind(aqi);
    }
    if let Some(bbox) = filters.bbox {
        push_point_bbox(query, "s.location", bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (s.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR s.city ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR s.voivodeship ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

/// Appends a planar bbox predicate on a point geography column.
fn push_point_bbox(query: &mut QueryBuilder<Postgres>, column: &str, bbox: Bbox) {
    query.push(" AND ");
    query.push(column);
    query.push(" IS NOT NULL AND ST_Intersects(");
    query.push(column);
    query.push("::geometry, ST_MakeEnvelope(");
    query.push_bind(bbox.min_lon);
    query.push(", ");
    query.push_bind(bbox.min_lat);
    query.push(", ");
    query.push_bind(bbox.max_lon);
    query.push(", ");
    query.push_bind(bbox.max_lat);
    query.push(", 4326))");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_stale_window_defaults_to_three_hours() {
        let source = SourceRow {
            key: SOURCE_KEY.to_string(),
            name: String::new(),
            license: None,
            attribution: None,
            terms_url: None,
            data_freshness: "LIVE".to_string(),
            enabled: true,
            license_status: "approved".to_string(),
            refresh_interval_secs: Some(3600),
            stale_after_secs: None,
            last_success_at: None,
            last_attempt_at: None,
            last_error: None,
        };
        assert_eq!(source.stale_after(), Duration::seconds(10_800));
    }
}
