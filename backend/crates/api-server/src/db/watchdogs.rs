//! Watchdog ownership, CRUD, and alert outbox queries.
//!
//! `target_endpoint` is sensitive and is never logged here. The alert outbox
//! `payload` and `dedupe_key` columns are internal and are never selected.

use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder, Transaction};
use uuid::Uuid;

use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{AlertEventSummary, GeoPoint, Page, WatchdogSummary};

/// The per-user watchdog limit enforced by [`create_watchdog`].
pub const MAX_WATCHDOGS_PER_USER: i64 = 20;

/// The one watchdog projection used by every query that returns a row.
///
/// Station labels fall back to the callsign, and the BTS operator comes from
/// the current derived site. Both joins are nullable because a target may be
/// cleared or a derived BTS site rebuilt away.
const WATCHDOG_COLUMNS: &str = "\
    w.id, w.user_id, w.name, w.channel_type, w.target_endpoint, \
    ST_Y(w.center_point::geometry)::float8 AS center_lat, \
    ST_X(w.center_point::geometry)::float8 AS center_lon, \
    w.radius_meters, w.teryt_code, w.station_id, w.bts_site_key, \
    w.satellite_norad_id, w.satellite_min_elevation_deg, \
    w.satellite_notify_before_min, \
    w.freq_min_hz, w.freq_max_hz, w.event_types, w.is_active, \
    w.quiet_hours_start_min, w.quiet_hours_end_min, w.quiet_hours_timezone, \
    w.digest_enabled, w.digest_hour, w.last_digest_at, \
    w.last_fired_at, w.created_at, w.updated_at, \
    COALESCE(s.station_name, s.callsign) AS station_name, \
    b.operator_key AS bts_operator_key, \
    sat.name AS satellite_name";

const WATCHDOG_JOINS: &str = " LEFT JOIN stations s ON s.id = w.station_id \
    LEFT JOIN bts_sites b ON b.site_key = w.bts_site_key \
    LEFT JOIN satellites sat ON sat.norad_cat_id = w.satellite_norad_id";

const WATCHDOG_RETURNING: &str = "\
    id, user_id, name, channel_type, target_endpoint, center_point, \
    radius_meters, teryt_code, station_id, bts_site_key, \
    satellite_norad_id, satellite_min_elevation_deg, satellite_notify_before_min, \
    freq_min_hz, freq_max_hz, event_types, is_active, \
    quiet_hours_start_min, quiet_hours_end_min, quiet_hours_timezone, \
    digest_enabled, digest_hour, last_digest_at, \
    last_fired_at, created_at, updated_at";

static GET_WATCHDOG_SQL: LazyLock<String> = LazyLock::new(|| {
    format!("SELECT {WATCHDOG_COLUMNS} FROM watchdogs w{WATCHDOG_JOINS} WHERE w.id = $1")
});

static INSERT_WATCHDOG_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "WITH w AS (\
             INSERT INTO watchdogs (\
                 user_id, name, channel_type, target_endpoint, center_point, \
                 radius_meters, teryt_code, freq_min_hz, freq_max_hz, event_types, is_active, \
                 station_id, bts_site_key, quiet_hours_start_min, quiet_hours_end_min, \
                 quiet_hours_timezone, digest_enabled, digest_hour, \
                 satellite_norad_id, satellite_min_elevation_deg, \
                 satellite_notify_before_min\
             ) VALUES (\
                 $1, $2, $3, $4, \
                 CASE WHEN $5::float8 IS NULL OR $6::float8 IS NULL \
                      THEN NULL \
                      ELSE ST_SetSRID(ST_MakePoint($6::float8, $5::float8), 4326)::geography \
                 END, \
                 $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, \
                 $20, $21, $22\
             ) RETURNING {WATCHDOG_RETURNING}\
         ) SELECT {WATCHDOG_COLUMNS} FROM w{WATCHDOG_JOINS}"
    )
});

static UPDATE_WATCHDOG_SQL: LazyLock<String> = LazyLock::new(|| {
    format!(
        "WITH w AS (\
             UPDATE watchdogs SET \
                 name = $2, channel_type = $3, target_endpoint = $4, \
                 center_point = CASE WHEN $5::float8 IS NULL OR $6::float8 IS NULL \
                      THEN NULL \
                      ELSE ST_SetSRID(ST_MakePoint($6::float8, $5::float8), 4326)::geography \
                 END, \
                 radius_meters = $7, teryt_code = $8, freq_min_hz = $9, \
                 freq_max_hz = $10, event_types = $11, is_active = $12, \
                 station_id = $13, bts_site_key = $14, \
                 quiet_hours_start_min = $15, quiet_hours_end_min = $16, \
                 quiet_hours_timezone = $17, digest_enabled = $18, digest_hour = $19, \
                 satellite_norad_id = $20, satellite_min_elevation_deg = $21, \
                 satellite_notify_before_min = $22 \
             WHERE id = $1 RETURNING {WATCHDOG_RETURNING}\
         ) SELECT {WATCHDOG_COLUMNS} FROM w{WATCHDOG_JOINS}"
    )
});

/// A validated set of watchdog columns shared by create and update.
#[derive(Clone)]
pub struct WatchdogValues {
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: String,
    pub center: Option<GeoPoint>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub bts_site_key: Option<String>,
    pub satellite_norad_id: Option<i64>,
    pub satellite_min_elevation_deg: i16,
    pub satellite_notify_before_min: i16,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
    pub quiet_hours_start_min: Option<i16>,
    pub quiet_hours_end_min: Option<i16>,
    pub quiet_hours_timezone: String,
    pub digest_enabled: bool,
    pub digest_hour: i16,
}

impl std::fmt::Debug for WatchdogValues {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogValues")
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("center", &self.center)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("bts_site_key", &self.bts_site_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .finish()
    }
}

#[derive(sqlx::FromRow)]
pub struct WatchdogRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: String,
    pub(crate) center_lat: Option<f64>,
    pub(crate) center_lon: Option<f64>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub station_name: Option<String>,
    pub bts_site_key: Option<String>,
    pub bts_operator_key: Option<String>,
    pub satellite_norad_id: Option<i64>,
    pub satellite_name: Option<String>,
    pub satellite_min_elevation_deg: i16,
    pub satellite_notify_before_min: i16,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
    pub quiet_hours_start_min: Option<i16>,
    pub quiet_hours_end_min: Option<i16>,
    pub quiet_hours_timezone: String,
    pub digest_enabled: bool,
    pub digest_hour: i16,
    pub last_digest_at: Option<DateTime<Utc>>,
    pub last_fired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl std::fmt::Debug for WatchdogRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogRow")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("center_lat", &self.center_lat)
            .field("center_lon", &self.center_lon)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("station_name", &self.station_name)
            .field("bts_site_key", &self.bts_site_key)
            .field("bts_operator_key", &self.bts_operator_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field("satellite_name", &self.satellite_name)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .field("last_digest_at", &self.last_digest_at)
            .field("last_fired_at", &self.last_fired_at)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl WatchdogRow {
    pub fn center(&self) -> Option<GeoPoint> {
        match (self.center_lat, self.center_lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        }
    }

    /// Build the wire shape. The endpoint is populated only for its owner;
    /// every other caller receives `target_masked: true`. WebPush watchdogs
    /// have no endpoint (subscriptions are managed separately), so their
    /// summary always carries `target_endpoint: null`.
    pub fn to_summary(&self, include_target_endpoint: bool) -> WatchdogSummary {
        let has_endpoint =
            !self.channel_type.eq_ignore_ascii_case("WEBPUSH") && !self.target_endpoint.is_empty();
        WatchdogSummary {
            id: self.id,
            name: self.name.clone(),
            channel_type: self.channel_type.clone(),
            target_endpoint: (include_target_endpoint && has_endpoint)
                .then(|| self.target_endpoint.clone()),
            target_masked: !include_target_endpoint && has_endpoint,
            center: self.center(),
            radius_meters: self.radius_meters,
            teryt_code: self.teryt_code.clone(),
            station_id: self.station_id,
            station_name: self.station_name.clone(),
            bts_site_key: self.bts_site_key.clone(),
            bts_operator_key: self.bts_operator_key.clone(),
            satellite_norad_id: self.satellite_norad_id,
            satellite_name: self.satellite_name.clone(),
            satellite_min_elevation_deg: self.satellite_min_elevation_deg,
            satellite_notify_before_min: self.satellite_notify_before_min,
            freq_min_hz: self.freq_min_hz,
            freq_max_hz: self.freq_max_hz,
            event_types: self.event_types.clone(),
            is_active: self.is_active,
            quiet_hours_start_min: self.quiet_hours_start_min,
            quiet_hours_end_min: self.quiet_hours_end_min,
            quiet_hours_timezone: self.quiet_hours_timezone.clone(),
            digest_enabled: self.digest_enabled,
            digest_hour: self.digest_hour,
            last_digest_at: self.last_digest_at,
            last_fired_at: self.last_fired_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// Start a read-only repeatable-read transaction so a page and its total see
/// the same snapshot even when rows are inserted or deleted concurrently.
pub(crate) async fn begin_repeatable_read<'a>(
    pool: &'a PgPool,
    context: &'static str,
) -> Result<Transaction<'a, Postgres>, ApiError> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| query_error(context, error))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *transaction)
        .await
        .map_err(|error| query_error(context, error))?;
    Ok(transaction)
}

/// List watchdogs newest first. `owner = None` lists every watchdog and is
/// only used by the admin `?all=true` path.
pub async fn list_watchdogs(
    pool: &PgPool,
    owner: Option<Uuid>,
    page: Pagination,
) -> Result<(Vec<WatchdogRow>, i64), ApiError> {
    let mut transaction = begin_repeatable_read(pool, "watchdog list begin").await?;

    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(WATCHDOG_COLUMNS);
    query.push(" FROM watchdogs w");
    query.push(WATCHDOG_JOINS);
    query.push(" WHERE TRUE");
    push_owner_filter(&mut query, owner);
    query.push(" ORDER BY w.created_at DESC, w.id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<WatchdogRow>()
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| query_error("watchdog list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM watchdogs w WHERE TRUE");
    push_owner_filter(&mut count, owner);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| query_error("watchdog count", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| query_error("watchdog list commit", error))?;

    Ok((rows, total))
}

fn push_owner_filter(builder: &mut QueryBuilder<Postgres>, owner: Option<Uuid>) {
    if let Some(owner) = owner {
        builder.push(" AND w.user_id = ");
        builder.push_bind(owner);
    }
}

pub async fn get_watchdog(pool: &PgPool, id: Uuid) -> Result<Option<WatchdogRow>, ApiError> {
    sqlx::query_as::<_, WatchdogRow>(GET_WATCHDOG_SQL.as_str())
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("watchdog get", error))
}

/// Whether a station target currently exists.
pub async fn station_exists(pool: &PgPool, id: Uuid) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM stations WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("watchdog station target", error))
}

/// Whether a derived BTS site target currently exists.
pub async fn bts_site_exists(pool: &PgPool, site_key: &str) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bts_sites WHERE site_key = $1)")
        .bind(site_key)
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("watchdog bts target", error))
}

/// Whether a satellite target currently exists.
pub async fn satellite_exists(pool: &PgPool, norad_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM satellites WHERE norad_cat_id = $1)")
        .bind(norad_id)
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("watchdog satellite target", error))
}

/// Insert a watchdog while holding a per-user advisory lock.
///
/// The lock serializes concurrent creates for the same user so the 20-watchdog
/// limit cannot be exceeded by two requests that both read 19. Returns `None`
/// when the limit has been reached.
pub async fn create_watchdog(
    pool: &PgPool,
    user_id: Uuid,
    values: &WatchdogValues,
) -> Result<Option<WatchdogRow>, ApiError> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| query_error("watchdog create begin", error))?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(user_id.to_string())
        .execute(&mut *transaction)
        .await
        .map_err(|error| query_error("watchdog create lock", error))?;

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM watchdogs WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| query_error("watchdog create count", error))?;

    if count >= MAX_WATCHDOGS_PER_USER {
        transaction
            .rollback()
            .await
            .map_err(|error| query_error("watchdog create rollback", error))?;
        return Ok(None);
    }

    let row = sqlx::query_as::<_, WatchdogRow>(INSERT_WATCHDOG_SQL.as_str())
        .bind(user_id)
        .bind(&values.name)
        .bind(&values.channel_type)
        .bind(&values.target_endpoint)
        .bind(values.center.map(|point| point.lat))
        .bind(values.center.map(|point| point.lon))
        .bind(values.radius_meters)
        .bind(values.teryt_code.as_deref())
        .bind(values.freq_min_hz)
        .bind(values.freq_max_hz)
        .bind(&values.event_types)
        .bind(values.is_active)
        .bind(values.station_id)
        .bind(values.bts_site_key.as_deref())
        .bind(values.quiet_hours_start_min)
        .bind(values.quiet_hours_end_min)
        .bind(&values.quiet_hours_timezone)
        .bind(values.digest_enabled)
        .bind(values.digest_hour)
        .bind(values.satellite_norad_id)
        .bind(values.satellite_min_elevation_deg)
        .bind(values.satellite_notify_before_min)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| query_error("watchdog create", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| query_error("watchdog create commit", error))?;

    Ok(Some(row))
}

pub async fn update_watchdog(
    pool: &PgPool,
    id: Uuid,
    values: &WatchdogValues,
) -> Result<Option<WatchdogRow>, ApiError> {
    sqlx::query_as::<_, WatchdogRow>(UPDATE_WATCHDOG_SQL.as_str())
        .bind(id)
        .bind(&values.name)
        .bind(&values.channel_type)
        .bind(&values.target_endpoint)
        .bind(values.center.map(|point| point.lat))
        .bind(values.center.map(|point| point.lon))
        .bind(values.radius_meters)
        .bind(values.teryt_code.as_deref())
        .bind(values.freq_min_hz)
        .bind(values.freq_max_hz)
        .bind(&values.event_types)
        .bind(values.is_active)
        .bind(values.station_id)
        .bind(values.bts_site_key.as_deref())
        .bind(values.quiet_hours_start_min)
        .bind(values.quiet_hours_end_min)
        .bind(&values.quiet_hours_timezone)
        .bind(values.digest_enabled)
        .bind(values.digest_hour)
        .bind(values.satellite_norad_id)
        .bind(values.satellite_min_elevation_deg)
        .bind(values.satellite_notify_before_min)
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("watchdog update", error))
}

/// Delete one watchdog. Returns `false` when it does not exist.
pub async fn delete_watchdog(pool: &PgPool, id: Uuid) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM watchdogs WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| query_error("watchdog delete", error))?
        .rows_affected();

    Ok(deleted > 0)
}

/// Queue one PENDING `TEST` alert through the SECURITY DEFINER
/// `queue_watchdog_test_alert()` helper. The dedupe key is a hash of a random
/// UUID, so repeated test alerts never collide with matcher events. The helper
/// keeps `rf_api` from needing table-level INSERT on `alert_events`.
pub async fn insert_test_alert(
    pool: &PgPool,
    watchdog_id: Uuid,
    user_id: Uuid,
    watchdog_name: &str,
) -> Result<(), ApiError> {
    let dedupe_key = hex::encode(Sha256::digest(Uuid::new_v4().to_string().as_bytes()));
    let title = "Testowy alert watchdoga";
    let body = format!(
        "To jest testowa wiadomość watchdoga „{watchdog_name}”. \
         Jeśli ją otrzymujesz, powiadomienia działają poprawnie."
    );

    sqlx::query_scalar::<_, Uuid>(
        "SELECT public.queue_watchdog_test_alert($1, $2, $3, $4, $5, $6)",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(watchdog_id.to_string())
    .bind(title)
    .bind(body)
    .bind(dedupe_key)
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("watchdog test alert insert", error))?;

    Ok(())
}

/// List alert events for one owner, optionally narrowed to one watchdog.
///
/// The caller resolves the watchdog owner first, so an admin viewing another
/// user's watchdog sees that owner's events rather than their own.
pub async fn list_alert_events(
    pool: &PgPool,
    user_id: Uuid,
    watchdog_id: Option<Uuid>,
    page: Pagination,
) -> Result<Page<AlertEventSummary>, ApiError> {
    let mut transaction = begin_repeatable_read(pool, "alert event list begin").await?;

    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT id, watchdog_id, user_id, event_type, entity_type, entity_id, title, body, \
                status, attempts, sent_at, error, created_at \
         FROM alert_events WHERE user_id = ",
    );
    query.push_bind(user_id);
    push_watchdog_filter(&mut query, watchdog_id);
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<AlertEventRow>()
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| query_error("alert event list", error))?;

    let mut count =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM alert_events WHERE user_id = ");
    count.push_bind(user_id);
    push_watchdog_filter(&mut count, watchdog_id);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| query_error("alert event count", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| query_error("alert event list commit", error))?;

    Ok(Page {
        items: rows.into_iter().map(AlertEventSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_watchdog_filter(builder: &mut QueryBuilder<Postgres>, watchdog_id: Option<Uuid>) {
    if let Some(watchdog_id) = watchdog_id {
        builder.push(" AND watchdog_id = ");
        builder.push_bind(watchdog_id);
    }
}

/// List the whole alert outbox for the admin delivery table.
///
/// `payload` and `dedupe_key` are internal and are never selected, and the
/// watchdogs table is never joined, so `target_endpoint` cannot leak.
pub async fn list_all_alert_events(
    pool: &PgPool,
    status: Option<&str>,
    page: Pagination,
) -> Result<Page<AlertEventSummary>, ApiError> {
    let mut transaction = begin_repeatable_read(pool, "admin alert event list begin").await?;

    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT id, watchdog_id, user_id, event_type, entity_type, entity_id, title, body, \
                status, attempts, sent_at, error, created_at \
         FROM alert_events WHERE TRUE",
    );
    push_status_filter(&mut query, status);
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<AlertEventRow>()
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| query_error("admin alert event list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM alert_events WHERE TRUE");
    push_status_filter(&mut count, status);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| query_error("admin alert event count", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| query_error("admin alert event list commit", error))?;

    Ok(Page {
        items: rows.into_iter().map(AlertEventSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_status_filter(builder: &mut QueryBuilder<Postgres>, status: Option<&str>) {
    if let Some(status) = status {
        builder.push(" AND status = ");
        builder.push_bind(status);
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AlertEventRow {
    id: Uuid,
    watchdog_id: Uuid,
    user_id: Uuid,
    event_type: String,
    entity_type: String,
    entity_id: String,
    title: String,
    body: String,
    status: String,
    attempts: i32,
    sent_at: Option<DateTime<Utc>>,
    error: Option<String>,
    created_at: DateTime<Utc>,
}

impl From<AlertEventRow> for AlertEventSummary {
    fn from(row: AlertEventRow) -> Self {
        Self {
            id: row.id,
            watchdog_id: row.watchdog_id,
            user_id: row.user_id,
            event_type: row.event_type,
            entity_type: row.entity_type,
            entity_id: row.entity_id,
            title: row.title,
            body: row.body,
            status: row.status,
            attempts: row.attempts,
            sent_at: row.sent_at,
            error: row.error,
            created_at: row.created_at,
        }
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "watchdog query failed",
        "watchdog data unavailable",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDPOINT: &str = "https://discord.com/api/webhooks/123456789012345678/secret-token";

    fn assert_redacted(debug: &str) {
        assert!(
            !debug.contains(ENDPOINT),
            "Debug must not expose target_endpoint: {debug}"
        );
        assert!(
            debug.contains("<redacted>"),
            "Debug must mark target_endpoint as redacted: {debug}"
        );
    }

    #[test]
    fn watchdog_values_and_rows_redact_target_endpoint() {
        let values = WatchdogValues {
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: ENDPOINT.to_string(),
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: 10,
            satellite_notify_before_min: 15,
            freq_min_hz: Some(145_000_000),
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
        };
        assert_redacted(&format!("{values:?}"));

        let row = WatchdogRow {
            id: Uuid::nil(),
            user_id: Some(Uuid::nil()),
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: ENDPOINT.to_string(),
            center_lat: None,
            center_lon: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            station_name: None,
            bts_site_key: None,
            bts_operator_key: None,
            satellite_norad_id: None,
            satellite_name: None,
            satellite_min_elevation_deg: 10,
            satellite_notify_before_min: 15,
            freq_min_hz: Some(145_000_000),
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
            last_fired_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        assert_redacted(&format!("{row:?}"));
    }
}
