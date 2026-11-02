//! Watchdog ownership, CRUD, and alert outbox queries.
//!
//! `target_endpoint` is sensitive and is never logged here. The alert outbox
//! `payload` and `dedupe_key` columns are internal and are never selected.

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{AlertEventSummary, GeoPoint, Page, WatchdogSummary};

/// The per-user watchdog limit enforced by [`create_watchdog`].
pub const MAX_WATCHDOGS_PER_USER: i64 = 20;

const WATCHDOG_COLUMNS: &str = "\
    w.id, w.user_id, w.name, w.channel_type, w.target_endpoint, \
    ST_Y(w.center_point::geometry)::float8 AS center_lat, \
    ST_X(w.center_point::geometry)::float8 AS center_lon, \
    w.radius_meters, w.teryt_code, w.freq_min_hz, w.freq_max_hz, \
    w.event_types, w.is_active, w.last_fired_at, w.created_at, w.updated_at";

const GET_WATCHDOG_SQL: &str = "\
    SELECT w.id, w.user_id, w.name, w.channel_type, w.target_endpoint, \
           ST_Y(w.center_point::geometry)::float8 AS center_lat, \
           ST_X(w.center_point::geometry)::float8 AS center_lon, \
           w.radius_meters, w.teryt_code, w.freq_min_hz, w.freq_max_hz, \
           w.event_types, w.is_active, w.last_fired_at, w.created_at, w.updated_at \
    FROM watchdogs w WHERE w.id = $1";

const INSERT_WATCHDOG_SQL: &str = "\
    INSERT INTO watchdogs (\
        user_id, name, channel_type, target_endpoint, center_point, \
        radius_meters, teryt_code, freq_min_hz, freq_max_hz, event_types, is_active\
    ) VALUES (\
        $1, $2, $3, $4, \
        CASE WHEN $5::float8 IS NULL OR $6::float8 IS NULL \
             THEN NULL \
             ELSE ST_SetSRID(ST_MakePoint($6::float8, $5::float8), 4326)::geography \
        END, \
        $7, $8, $9, $10, $11, $12\
    ) RETURNING \
        id, user_id, name, channel_type, target_endpoint, \
        ST_Y(center_point::geometry)::float8 AS center_lat, \
        ST_X(center_point::geometry)::float8 AS center_lon, \
        radius_meters, teryt_code, freq_min_hz, freq_max_hz, \
        event_types, is_active, last_fired_at, created_at, updated_at";

const UPDATE_WATCHDOG_SQL: &str = "\
    UPDATE watchdogs SET \
        name = $2, channel_type = $3, target_endpoint = $4, \
        center_point = CASE WHEN $5::float8 IS NULL OR $6::float8 IS NULL \
             THEN NULL \
             ELSE ST_SetSRID(ST_MakePoint($6::float8, $5::float8), 4326)::geography \
        END, \
        radius_meters = $7, teryt_code = $8, freq_min_hz = $9, \
        freq_max_hz = $10, event_types = $11, is_active = $12 \
    WHERE id = $1 RETURNING \
        id, user_id, name, channel_type, target_endpoint, \
        ST_Y(center_point::geometry)::float8 AS center_lat, \
        ST_X(center_point::geometry)::float8 AS center_lon, \
        radius_meters, teryt_code, freq_min_hz, freq_max_hz, \
        event_types, is_active, last_fired_at, created_at, updated_at";

/// A validated set of watchdog columns shared by create and update.
#[derive(Debug, Clone)]
pub struct WatchdogValues {
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: String,
    pub center: Option<GeoPoint>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
}

#[derive(Debug, sqlx::FromRow)]
pub struct WatchdogRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: String,
    center_lat: Option<f64>,
    center_lon: Option<f64>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
    pub last_fired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl WatchdogRow {
    pub fn center(&self) -> Option<GeoPoint> {
        match (self.center_lat, self.center_lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        }
    }

    /// Build the wire shape. The endpoint is populated only for its owner;
    /// every other caller receives `target_masked: true`.
    pub fn to_summary(&self, include_target_endpoint: bool) -> WatchdogSummary {
        WatchdogSummary {
            id: self.id,
            name: self.name.clone(),
            channel_type: self.channel_type.clone(),
            target_endpoint: include_target_endpoint.then(|| self.target_endpoint.clone()),
            target_masked: !include_target_endpoint,
            center: self.center(),
            radius_meters: self.radius_meters,
            teryt_code: self.teryt_code.clone(),
            freq_min_hz: self.freq_min_hz,
            freq_max_hz: self.freq_max_hz,
            event_types: self.event_types.clone(),
            is_active: self.is_active,
            last_fired_at: self.last_fired_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// List watchdogs newest first. `owner = None` lists every watchdog and is
/// only used by the admin `?all=true` path.
pub async fn list_watchdogs(
    pool: &PgPool,
    owner: Option<Uuid>,
    page: Pagination,
) -> Result<(Vec<WatchdogRow>, i64), ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(WATCHDOG_COLUMNS);
    query.push(" FROM watchdogs w WHERE TRUE");
    push_owner_filter(&mut query, owner);
    query.push(" ORDER BY w.created_at DESC, w.id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<WatchdogRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("watchdog list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM watchdogs w WHERE TRUE");
    push_owner_filter(&mut count, owner);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("watchdog count", error))?;

    Ok((rows, total))
}

fn push_owner_filter(builder: &mut QueryBuilder<Postgres>, owner: Option<Uuid>) {
    if let Some(owner) = owner {
        builder.push(" AND w.user_id = ");
        builder.push_bind(owner);
    }
}

pub async fn get_watchdog(pool: &PgPool, id: Uuid) -> Result<Option<WatchdogRow>, ApiError> {
    sqlx::query_as::<_, WatchdogRow>(GET_WATCHDOG_SQL)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("watchdog get", error))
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

    let row = sqlx::query_as::<_, WatchdogRow>(INSERT_WATCHDOG_SQL)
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
    sqlx::query_as::<_, WatchdogRow>(UPDATE_WATCHDOG_SQL)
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

/// Queue one PENDING `TEST` alert. The dedupe key is a hash of a random UUID,
/// so repeated test alerts never collide with matcher events.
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

    sqlx::query(
        "INSERT INTO alert_events (\
             watchdog_id, user_id, event_type, entity_type, entity_id, \
             title, body, dedupe_key, status\
         ) VALUES ($1, $2, 'TEST', 'TEST', $3, $4, $5, $6, 'PENDING')",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(watchdog_id.to_string())
    .bind(title)
    .bind(body)
    .bind(dedupe_key)
    .execute(pool)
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
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("alert event list", error))?;

    let mut count =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM alert_events WHERE user_id = ");
    count.push_bind(user_id);
    push_watchdog_filter(&mut count, watchdog_id);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("alert event count", error))?;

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
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("admin alert event list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM alert_events WHERE TRUE");
    push_status_filter(&mut count, status);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("admin alert event count", error))?;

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
    tracing::error!(%error, context = context, "watchdog query failed");
    ApiError::internal("watchdog data unavailable")
}
