//! Watchdog CRUD, test alerts, and alert-event reads.
//!
//! Every route is mounted under the protected router, so authentication and
//! CSRF are enforced by the shared middleware. The `target_endpoint` value is
//! returned only to its owner and is never logged.

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::AppState;
use crate::db::stations::Pagination;
use crate::db::watchdogs::{self, WatchdogRow, WatchdogValues};
use crate::error::ApiError;
use crate::models::{
    AlertEventQuery, AlertEventSummary, CurrentUser, GeoPoint, Page, Role, WatchdogCreateRequest,
    WatchdogQuery, WatchdogSummary, WatchdogUpdateRequest,
};

const KNOWN_EVENT_TYPES: [&str; 14] = [
    "STATION_NEW",
    "STATION_CHANGED",
    "STATION_EXPIRED",
    "CHANNEL_NEW",
    "CHANNEL_CHANGED",
    "CHANNEL_EXPIRED",
    "REPEATER_NEW",
    "REPEATER_CHANGED",
    "REPEATER_STATUS",
    "BTS_NEW",
    "BTS_CHANGED",
    "BTS_MATCH_CHANGED",
    "BTS_EXPIRED",
    "SATELLITE_PASS",
];

const MAX_NAME_CHARS: usize = 100;
const MIN_RADIUS_METERS: i32 = 100;
const MAX_RADIUS_METERS: i32 = 500_000;
const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;
const TEST_ALERT_WINDOW_SECS: u64 = 60;
/// Per-user create limit from the design's security section.
const CREATE_WINDOW_SECS: u64 = 60 * 60;
const MAX_CREATES_PER_WINDOW: i64 = 10;
/// Quiet hours are evaluated in this fixed timezone (the UI labels it too).
const QUIET_TIMEZONE: &str = "Europe/Warsaw";
/// Default local hour for an enabled daily digest.
const DEFAULT_DIGEST_HOUR: i16 = 8;
/// Default minimum elevation for a satellite pass watchdog.
const DEFAULT_SATELLITE_MIN_ELEVATION_DEG: i16 = 10;
/// Default reminder lead time (minutes before AOS) for a satellite watchdog.
const DEFAULT_SATELLITE_NOTIFY_BEFORE_MIN: i16 = 15;

/// Atomically increments the per-user create counter and ensures it has a TTL.
///
/// A separate `INCR` followed by `EXPIRE` can leave a key without a TTL when
/// the process dies between the two commands. Such a key would rate-limit the
/// user forever, so the script also repairs a key that has no expiry.
const CREATE_RATE_LIMIT_SCRIPT: &str = r"
local count = redis.call('INCR', KEYS[1])
if redis.call('TTL', KEYS[1]) < 0 then
    redis.call('EXPIRE', KEYS[1], ARGV[1])
end
return count
";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/watchdogs",
            get(list_watchdogs).post(create_watchdog),
        )
        .route("/api/v1/watchdogs/events", get(list_own_events))
        .route(
            "/api/v1/watchdogs/{id}",
            patch(update_watchdog).delete(delete_watchdog),
        )
        .route("/api/v1/watchdogs/{id}/test", post(queue_test_alert))
        .route("/api/v1/watchdogs/{id}/events", get(list_watchdog_events))
}

pub async fn list_watchdogs(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<WatchdogQuery>,
) -> Result<Json<Page<WatchdogSummary>>, ApiError> {
    let page = pagination(query.limit, query.offset);
    let all = query.all.unwrap_or(false) && user.role == Role::Admin;

    let (rows, total) =
        watchdogs::list_watchdogs(&state.db, (!all).then_some(user.id), page).await?;

    Ok(Json(Page {
        items: rows
            .iter()
            .map(|row| row.to_summary(row.user_id == Some(user.id)))
            .collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    }))
}

pub async fn create_watchdog(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<WatchdogCreateRequest>,
) -> Result<(StatusCode, Json<WatchdogSummary>), ApiError> {
    let values = validate_create(payload)?;
    validate_target_existence(&state.db, &values, TargetChecks::ALL).await?;
    enforce_create_rate_limit(&state, user.id).await?;

    let row = watchdogs::create_watchdog(&state.db, user.id, &values)
        .await?
        .ok_or_else(|| {
            ApiError::conflict(format!(
                "watchdog limit of {} reached",
                watchdogs::MAX_WATCHDOGS_PER_USER
            ))
        })?;

    Ok((StatusCode::CREATED, Json(row.to_summary(true))))
}

pub async fn update_watchdog(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<WatchdogUpdateRequest>,
) -> Result<Json<WatchdogSummary>, ApiError> {
    if payload.is_empty() {
        return Err(ApiError::bad_request(
            "at least one watchdog field must be provided",
        ));
    }

    let existing = load_manageable(&state.db, id, &user).await?;
    let checks = TargetChecks::for_update(&payload);
    let values = validate_values(apply_update(&existing, payload))?;
    // Only targets supplied in this PATCH are revalidated. An unchanged
    // station/BTS/satellite target that later disappeared must not block
    // updates to unrelated fields such as the name or digest schedule.
    validate_target_existence(&state.db, &values, checks).await?;
    let row = watchdogs::update_watchdog(&state.db, id, &values)
        .await?
        .ok_or_else(|| ApiError::not_found("watchdog not found"))?;

    Ok(Json(row.to_summary(row.user_id == Some(user.id))))
}

pub async fn delete_watchdog(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Extension(user): Extension<CurrentUser>,
) -> Result<StatusCode, ApiError> {
    load_manageable(&state.db, id, &user).await?;

    if watchdogs::delete_watchdog(&state.db, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("watchdog not found"))
    }
}

pub async fn queue_test_alert(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Extension(user): Extension<CurrentUser>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let watchdog = load_manageable(&state.db, id, &user).await?;
    let owner_id = watchdog
        .user_id
        .ok_or_else(|| ApiError::conflict("watchdog has no owner"))?;

    enforce_test_rate_limit(&state, watchdog.id).await?;
    if let Err(error) =
        watchdogs::insert_test_alert(&state.db, watchdog.id, owner_id, &watchdog.name).await
    {
        // The Redis slot was taken before the insert. Release it so a transient
        // database error does not lock the user out of test alerts for a minute.
        release_test_rate_limit(&state, watchdog.id).await;
        return Err(error);
    }

    Ok((StatusCode::ACCEPTED, Json(json!({"queued": true}))))
}

pub async fn list_watchdog_events(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<AlertEventQuery>,
) -> Result<Json<Page<AlertEventSummary>>, ApiError> {
    let watchdog = load_manageable(&state.db, id, &user).await?;
    let page = pagination(query.limit, query.offset);

    let Some(owner_id) = watchdog.user_id else {
        return Ok(Json(Page {
            items: Vec::new(),
            total: 0,
            limit: page.limit,
            offset: page.offset,
        }));
    };

    Ok(Json(
        watchdogs::list_alert_events(&state.db, owner_id, Some(watchdog.id), page).await?,
    ))
}

pub async fn list_own_events(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<AlertEventQuery>,
) -> Result<Json<Page<AlertEventSummary>>, ApiError> {
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        watchdogs::list_alert_events(&state.db, user.id, None, page).await?,
    ))
}

/// Load a watchdog and enforce owner-or-admin access. Non-owners receive 404
/// so the endpoint does not disclose whether someone else's watchdog exists.
async fn load_manageable(
    pool: &sqlx::PgPool,
    id: Uuid,
    user: &CurrentUser,
) -> Result<WatchdogRow, ApiError> {
    let row = watchdogs::get_watchdog(pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("watchdog not found"))?;

    if user.role == Role::Admin || row.user_id == Some(user.id) {
        Ok(row)
    } else {
        Err(ApiError::not_found("watchdog not found"))
    }
}

async fn enforce_create_rate_limit(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    let mut connection = state
        .redis
        .get()
        .await
        .map_err(|error| rate_limiter_unavailable("create", error))?;
    let key = format!("watchdog:create:{user_id}");

    let count: i64 = deadpool_redis::redis::cmd("EVAL")
        .arg(CREATE_RATE_LIMIT_SCRIPT)
        .arg(1)
        .arg(&key)
        .arg(CREATE_WINDOW_SECS)
        .query_async(&mut connection)
        .await
        .map_err(|error| rate_limiter_unavailable("create", error))?;

    if count > MAX_CREATES_PER_WINDOW {
        return Err(ApiError::too_many_requests(
            "Osiągnięto limit tworzenia watchdogów: maksymalnie 10 na godzinę.",
        ));
    }

    Ok(())
}

async fn enforce_test_rate_limit(state: &AppState, watchdog_id: Uuid) -> Result<(), ApiError> {
    let mut connection = state
        .redis
        .get()
        .await
        .map_err(|error| rate_limiter_unavailable("test alert", error))?;
    let key = format!("watchdog:test:{watchdog_id}");

    let acquired: Option<String> = deadpool_redis::redis::cmd("SET")
        .arg(&key)
        .arg("1")
        .arg("NX")
        .arg("EX")
        .arg(TEST_ALERT_WINDOW_SECS)
        .query_async(&mut connection)
        .await
        .map_err(|error| rate_limiter_unavailable("test alert", error))?;

    if acquired.is_none() {
        return Err(ApiError::too_many_requests(
            "a test alert was already queued; try again in a minute",
        ));
    }

    Ok(())
}

/// Best-effort release of a test-alert slot after the database insert failed.
async fn release_test_rate_limit(state: &AppState, watchdog_id: Uuid) {
    let key = format!("watchdog:test:{watchdog_id}");
    let mut connection = match state.redis.get().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::warn!(
                %error,
                watchdog_id = %watchdog_id,
                "could not release watchdog test-alert slot"
            );
            return;
        }
    };

    if let Err(error) = deadpool_redis::redis::cmd("DEL")
        .arg(&key)
        .query_async::<i64>(&mut connection)
        .await
    {
        tracing::warn!(
            %error,
            watchdog_id = %watchdog_id,
            "could not release watchdog test-alert slot"
        );
    }
}

fn rate_limiter_unavailable(operation: &'static str, error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, operation, "watchdog rate limiter unavailable");
    ApiError::internal("rate limiter unavailable")
}

fn pagination(limit: Option<u32>, offset: Option<u32>) -> Pagination {
    Pagination {
        limit: i64::from(limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)),
        offset: i64::from(offset.unwrap_or(0)),
    }
}

fn validate_create(payload: WatchdogCreateRequest) -> Result<WatchdogValues, ApiError> {
    validate_values(WatchdogValues {
        name: payload.name,
        channel_type: payload.channel_type,
        target_endpoint: payload.target_endpoint,
        center: payload.center,
        radius_meters: payload.radius_meters,
        teryt_code: payload.teryt_code,
        station_id: payload.station_id,
        bts_site_key: payload.bts_site_key,
        satellite_norad_id: payload.satellite_norad_id,
        satellite_min_elevation_deg: payload
            .satellite_min_elevation_deg
            .unwrap_or(DEFAULT_SATELLITE_MIN_ELEVATION_DEG),
        satellite_notify_before_min: payload
            .satellite_notify_before_min
            .unwrap_or(DEFAULT_SATELLITE_NOTIFY_BEFORE_MIN),
        freq_min_hz: payload.freq_min_hz,
        freq_max_hz: payload.freq_max_hz,
        event_types: payload.event_types,
        is_active: payload.is_active.unwrap_or(true),
        quiet_hours_start_min: payload.quiet_hours_start_min,
        quiet_hours_end_min: payload.quiet_hours_end_min,
        quiet_hours_timezone: payload
            .quiet_hours_timezone
            .unwrap_or_else(|| QUIET_TIMEZONE.to_string()),
        digest_enabled: payload.digest_enabled.unwrap_or(false),
        digest_hour: payload.digest_hour.unwrap_or(DEFAULT_DIGEST_HOUR),
    })
}

fn apply_update(existing: &WatchdogRow, payload: WatchdogUpdateRequest) -> WatchdogValues {
    WatchdogValues {
        name: payload.name.unwrap_or_else(|| existing.name.clone()),
        channel_type: payload
            .channel_type
            .unwrap_or_else(|| existing.channel_type.clone()),
        target_endpoint: payload
            .target_endpoint
            .unwrap_or_else(|| existing.target_endpoint.clone()),
        center: payload.center.unwrap_or_else(|| existing.center()),
        radius_meters: payload.radius_meters.unwrap_or(existing.radius_meters),
        teryt_code: payload
            .teryt_code
            .unwrap_or_else(|| existing.teryt_code.clone()),
        station_id: payload.station_id.unwrap_or(existing.station_id),
        bts_site_key: payload
            .bts_site_key
            .unwrap_or_else(|| existing.bts_site_key.clone()),
        satellite_norad_id: payload
            .satellite_norad_id
            .unwrap_or(existing.satellite_norad_id),
        satellite_min_elevation_deg: if payload.satellite_norad_id == Some(None) {
            DEFAULT_SATELLITE_MIN_ELEVATION_DEG
        } else {
            payload
                .satellite_min_elevation_deg
                .unwrap_or(existing.satellite_min_elevation_deg)
        },
        satellite_notify_before_min: if payload.satellite_norad_id == Some(None) {
            DEFAULT_SATELLITE_NOTIFY_BEFORE_MIN
        } else {
            payload
                .satellite_notify_before_min
                .unwrap_or(existing.satellite_notify_before_min)
        },
        freq_min_hz: payload.freq_min_hz.unwrap_or(existing.freq_min_hz),
        freq_max_hz: payload.freq_max_hz.unwrap_or(existing.freq_max_hz),
        event_types: payload
            .event_types
            .unwrap_or_else(|| existing.event_types.clone()),
        is_active: payload.is_active.unwrap_or(existing.is_active),
        quiet_hours_start_min: payload
            .quiet_hours_start_min
            .unwrap_or(existing.quiet_hours_start_min),
        quiet_hours_end_min: payload
            .quiet_hours_end_min
            .unwrap_or(existing.quiet_hours_end_min),
        quiet_hours_timezone: payload
            .quiet_hours_timezone
            .unwrap_or_else(|| existing.quiet_hours_timezone.clone()),
        digest_enabled: payload.digest_enabled.unwrap_or(existing.digest_enabled),
        digest_hour: payload.digest_hour.unwrap_or(existing.digest_hour),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TargetChecks {
    station: bool,
    bts_site: bool,
    satellite: bool,
}

impl TargetChecks {
    const ALL: Self = Self {
        station: true,
        bts_site: true,
        satellite: true,
    };

    fn for_update(payload: &WatchdogUpdateRequest) -> Self {
        Self {
            station: payload.station_id.is_some(),
            bts_site: payload.bts_site_key.is_some(),
            satellite: payload.satellite_norad_id.is_some(),
        }
    }
}

async fn validate_target_existence(
    pool: &sqlx::PgPool,
    values: &WatchdogValues,
    checks: TargetChecks,
) -> Result<(), ApiError> {
    if checks.station
        && let Some(station_id) = values.station_id
        && !watchdogs::station_exists(pool, station_id).await?
    {
        return Err(ApiError::bad_request_with_code(
            "station_not_found",
            "station_id does not reference an existing station",
        ));
    }
    if checks.bts_site
        && let Some(site_key) = values.bts_site_key.as_deref()
        && !watchdogs::bts_site_exists(pool, site_key).await?
    {
        return Err(ApiError::bad_request_with_code(
            "bts_site_not_found",
            "bts_site_key does not reference an existing BTS site",
        ));
    }
    if checks.satellite
        && let Some(norad_id) = values.satellite_norad_id
        && !watchdogs::satellite_exists(pool, norad_id).await?
    {
        return Err(ApiError::bad_request_with_code(
            "satellite_not_found",
            "satellite_norad_id does not reference an existing satellite",
        ));
    }
    Ok(())
}

fn validate_values(values: WatchdogValues) -> Result<WatchdogValues, ApiError> {
    let name = values.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ApiError::bad_request("name must be at most 100 characters"));
    }

    let channel_type = values.channel_type.trim().to_ascii_uppercase();
    match channel_type.as_str() {
        "DISCORD_WEBHOOK" | "TELEGRAM" | "WEBPUSH" => {}
        _ => {
            return Err(ApiError::unprocessable(
                "channel_type must be DISCORD_WEBHOOK, TELEGRAM, or WEBPUSH",
            ));
        }
    }

    let target_endpoint = if channel_type == "WEBPUSH" {
        // WebPush watchdogs deliver to the owner's registered browser
        // subscriptions; any supplied target endpoint is ignored and never
        // persisted or returned in summaries.
        ""
    } else {
        let endpoint = values.target_endpoint.trim();
        if endpoint.is_empty() {
            return Err(ApiError::bad_request("target_endpoint must not be empty"));
        }
        match channel_type.as_str() {
            "DISCORD_WEBHOOK" => validate_discord_webhook(endpoint)?,
            "TELEGRAM" => validate_telegram_target(endpoint)?,
            _ => unreachable!("channel type was validated above"),
        }
        endpoint
    };

    let center = match values.center {
        Some(point) => Some(validate_point(point)?),
        None => None,
    };

    if let Some(radius) = values.radius_meters
        && !(MIN_RADIUS_METERS..=MAX_RADIUS_METERS).contains(&radius)
    {
        return Err(ApiError::bad_request(
            "radius_meters must be between 100 and 500000",
        ));
    }

    let teryt_code = normalize_teryt(values.teryt_code)?;
    let bts_site_key = normalize_bts_site_key(values.bts_site_key)?;

    for (field, value) in [
        ("freq_min_hz", values.freq_min_hz),
        ("freq_max_hz", values.freq_max_hz),
    ] {
        if value.is_some_and(|value| value <= 0) {
            return Err(ApiError::bad_request(format!(
                "{field} must be a positive frequency"
            )));
        }
    }
    if let (Some(min), Some(max)) = (values.freq_min_hz, values.freq_max_hz)
        && min > max
    {
        return Err(ApiError::bad_request(
            "freq_min_hz must not exceed freq_max_hz",
        ));
    }

    if !(0..=90).contains(&values.satellite_min_elevation_deg) {
        return Err(ApiError::bad_request(
            "satellite_min_elevation_deg must be between 0 and 90",
        ));
    }
    if !(0..=180).contains(&values.satellite_notify_before_min) {
        return Err(ApiError::bad_request(
            "satellite_notify_before_min must be between 0 and 180",
        ));
    }
    if let Some(norad_id) = values.satellite_norad_id {
        if norad_id <= 0 {
            return Err(ApiError::bad_request(
                "satellite_norad_id must be a positive integer",
            ));
        }
        if center.is_none() {
            return Err(ApiError::bad_request(
                "satellite target requires center (observer coordinates)",
            ));
        }
        if values.station_id.is_some()
            || bts_site_key.is_some()
            || teryt_code.is_some()
            || values.freq_min_hz.is_some()
            || values.freq_max_hz.is_some()
        {
            return Err(ApiError::unprocessable_with_code(
                "satellite_target_conflict",
                "satellite target cannot be combined with station, BTS, TERYT, or frequency targets",
            ));
        }
    }

    let mut event_types = Vec::with_capacity(values.event_types.len());
    for raw in values.event_types {
        let event_type = raw.trim().to_ascii_uppercase();
        if !KNOWN_EVENT_TYPES.contains(&event_type.as_str()) {
            return Err(ApiError::bad_request(format!(
                "unknown event type: {event_type}"
            )));
        }
        if !event_types.contains(&event_type) {
            event_types.push(event_type);
        }
    }
    if values.satellite_norad_id.is_some() {
        // A satellite target is driven solely by the pass reminder scheduler;
        // auto-add its event type when absent, then reject every other event
        // type so the stored subscription is exactly ["SATELLITE_PASS"].
        if !event_types
            .iter()
            .any(|event_type| event_type == "SATELLITE_PASS")
        {
            event_types.push("SATELLITE_PASS".to_string());
        }
        if event_types
            .iter()
            .any(|event_type| event_type != "SATELLITE_PASS")
        {
            return Err(ApiError::unprocessable_with_code(
                "satellite_target_conflict",
                "satellite target only supports the SATELLITE_PASS event type",
            ));
        }
    } else if event_types.is_empty() {
        return Err(ApiError::bad_request(
            "event_types must contain at least one event type",
        ));
    }

    let quiet_hours_timezone = values.quiet_hours_timezone.trim();
    if quiet_hours_timezone != QUIET_TIMEZONE {
        return Err(ApiError::bad_request(
            "quiet_hours_timezone must be Europe/Warsaw",
        ));
    }
    match (values.quiet_hours_start_min, values.quiet_hours_end_min) {
        (None, None) => {}
        (Some(_), None) | (None, Some(_)) => {
            return Err(ApiError::bad_request(
                "quiet_hours_start_min and quiet_hours_end_min must both be set or both null",
            ));
        }
        (Some(start), Some(end)) => {
            if !(0..=1439).contains(&start) || !(0..=1439).contains(&end) {
                return Err(ApiError::bad_request(
                    "quiet_hours_start_min and quiet_hours_end_min must be between 0 and 1439",
                ));
            }
            if start == end {
                return Err(ApiError::bad_request(
                    "quiet_hours_start_min must differ from quiet_hours_end_min",
                ));
            }
        }
    }
    if !(0..=23).contains(&values.digest_hour) {
        return Err(ApiError::bad_request(
            "digest_hour must be between 0 and 23",
        ));
    }

    if center.is_none()
        && teryt_code.is_none()
        && values.freq_min_hz.is_none()
        && values.station_id.is_none()
        && bts_site_key.is_none()
        && values.satellite_norad_id.is_none()
    {
        return Err(ApiError::bad_request(
            "at least one of center, teryt_code, freq_min_hz, station_id, bts_site_key, or satellite_norad_id is required",
        ));
    }

    Ok(WatchdogValues {
        name: name.to_string(),
        channel_type,
        target_endpoint: target_endpoint.to_string(),
        center,
        radius_meters: values.radius_meters,
        teryt_code,
        satellite_norad_id: values.satellite_norad_id,
        satellite_min_elevation_deg: values.satellite_min_elevation_deg,
        satellite_notify_before_min: values.satellite_notify_before_min,
        station_id: values.station_id,
        bts_site_key,
        freq_min_hz: values.freq_min_hz,
        freq_max_hz: values.freq_max_hz,
        event_types,
        is_active: values.is_active,
        quiet_hours_start_min: values.quiet_hours_start_min,
        quiet_hours_end_min: values.quiet_hours_end_min,
        quiet_hours_timezone: quiet_hours_timezone.to_string(),
        digest_enabled: values.digest_enabled,
        digest_hour: values.digest_hour,
    })
}

fn validate_point(point: GeoPoint) -> Result<GeoPoint, ApiError> {
    if !point.lat.is_finite() || !(-90.0..=90.0).contains(&point.lat) {
        return Err(ApiError::bad_request(
            "center.lat must be a finite number between -90 and 90",
        ));
    }
    if !point.lon.is_finite() || !(-180.0..=180.0).contains(&point.lon) {
        return Err(ApiError::bad_request(
            "center.lon must be a finite number between -180 and 180",
        ));
    }

    Ok(point)
}

fn normalize_teryt(raw: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let teryt = raw.trim();
    if teryt.is_empty() {
        return Ok(None);
    }
    if !(2..=7).contains(&teryt.len()) || !teryt.chars().all(|character| character.is_ascii_digit())
    {
        return Err(ApiError::bad_request("teryt_code must be 2 to 7 digits"));
    }

    Ok(Some(teryt.to_string()))
}

fn normalize_bts_site_key(raw: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let key = raw.trim();
    if !valid_bts_site_key(key) {
        return Err(ApiError::unprocessable_with_code(
            "invalid_bts_site_key",
            "bts_site_key must match uke:<16 lowercase hex> or cell:<digits>",
        ));
    }

    Ok(Some(key.to_string()))
}

/// Mirrors the `bts_sites.site_key` shape: `uke:` plus 16 lowercase hex
/// characters or `cell:` plus one or more decimal digits.
fn valid_bts_site_key(value: &str) -> bool {
    if let Some(hex) = value.strip_prefix("uke:") {
        return hex.len() == 16
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    }
    if let Some(digits) = value.strip_prefix("cell:") {
        return !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    }
    false
}

fn validate_discord_webhook(raw: &str) -> Result<(), ApiError> {
    let invalid = || {
        ApiError::bad_request(
            "target_endpoint must be a Discord webhook URL under \
             https://discord.com/api/webhooks/ or https://discordapp.com/api/webhooks/",
        )
    };

    let url = Url::parse(raw).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(invalid());
    }

    let host = url.host_str().unwrap_or_default();
    if host != "discord.com" && host != "discordapp.com" {
        return Err(invalid());
    }

    let segments: Vec<&str> = url
        .path_segments()
        .map(|segments| segments.collect())
        .unwrap_or_default();
    if segments.len() != 4 || segments[0] != "api" || segments[1] != "webhooks" {
        return Err(invalid());
    }
    if segments[2].is_empty()
        || !segments[2]
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return Err(invalid());
    }
    if segments[3].is_empty()
        || !segments[3].chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return Err(invalid());
    }

    Ok(())
}

fn validate_telegram_target(raw: &str) -> Result<(), ApiError> {
    let valid = if let Some(channel) = raw.strip_prefix('@') {
        !channel.is_empty()
            && channel
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
    } else {
        let digits = raw.strip_prefix('-').unwrap_or(raw);
        !digits.is_empty() && digits.chars().all(|character| character.is_ascii_digit())
    };

    if valid {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "target_endpoint must be a numeric chat id or @channel for Telegram",
        ))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn values(target: &str, channel_type: &str) -> WatchdogValues {
        WatchdogValues {
            name: "Watchdog".to_string(),
            channel_type: channel_type.to_string(),
            target_endpoint: target.to_string(),
            center: Some(GeoPoint {
                lat: 52.2297,
                lon: 21.0122,
            }),
            radius_meters: Some(50_000),
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: 10,
            satellite_notify_before_min: 15,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
        }
    }

    #[test]
    fn discord_webhook_guard_accepts_only_official_https_urls() {
        for target in [
            "https://discord.com/api/webhooks/123456789012345678/token_ABC-123.xyz",
            "https://discordapp.com/api/webhooks/123456789012345678/token",
            "https://discord.com/api/webhooks/1/a?wait=true",
        ] {
            assert!(
                validate_discord_webhook(target).is_ok(),
                "{target} must be accepted"
            );
        }

        for target in [
            "https://example.com/api/webhooks/123/token",
            "http://discord.com/api/webhooks/123/token",
            "https://discord.com.evil.test/api/webhooks/123/token",
            "https://discord.com/channels/123/token",
            "https://discord.com/api/webhooks/not-numeric/token",
            "https://discord.com/api/webhooks/123/",
            "https://discord.com/api/webhooks/123/token/extra",
            "https://discord.com:8443/api/webhooks/123/token",
        ] {
            assert!(
                validate_discord_webhook(target).is_err(),
                "{target} must be rejected"
            );
        }
    }

    #[test]
    fn telegram_target_guard_accepts_numeric_ids_and_channels() {
        for target in ["-1001234567890", "123456789", "@channel_name", "@Channel1"] {
            assert!(
                validate_telegram_target(target).is_ok(),
                "{target} must be accepted"
            );
        }

        for target in ["", "channel", "@bad-name", "@", "-", "12a", "+123"] {
            assert!(
                validate_telegram_target(target).is_err(),
                "{target} must be rejected"
            );
        }
    }

    #[test]
    fn webpush_is_accepted_with_ignored_endpoint_and_unknown_channels_are_rejected() {
        let webpush = validate_values(values("https://example.test/push", "WEBPUSH"))
            .expect("WebPush watchdogs are supported");
        assert_eq!(webpush.channel_type, "WEBPUSH");
        assert_eq!(webpush.target_endpoint, "");
        let empty = validate_values(values("", "WEBPUSH")).expect("empty target is fine");
        assert_eq!(empty.target_endpoint, "");
        assert!(validate_values(values("123", "EMAIL")).is_err());
    }

    #[test]
    fn merged_validation_requires_a_target_filter() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");
        merged.center = None;
        assert!(validate_values(merged.clone()).is_err());

        merged.teryt_code = Some("1465".to_string());
        assert!(validate_values(merged.clone()).is_ok());

        merged.teryt_code = None;
        merged.freq_min_hz = Some(145_000_000);
        assert!(validate_values(merged.clone()).is_ok());

        merged.freq_min_hz = None;
        merged.station_id = Some(Uuid::nil());
        assert!(validate_values(merged.clone()).is_ok());

        merged.station_id = None;
        merged.bts_site_key = Some("uke:0123456789abcdef".to_string());
        assert!(validate_values(merged).is_ok());
    }

    #[test]
    fn bts_site_keys_are_trimmed_and_strictly_validated() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");
        merged.center = None;
        for valid in [
            "uke:0123456789abcdef",
            "uke:ffffffffffffffff",
            "cell:0",
            "cell:4103",
        ] {
            merged.bts_site_key = Some(format!("  {valid}  "));
            let validated = validate_values(merged.clone()).expect("valid site key");
            assert_eq!(validated.bts_site_key.as_deref(), Some(valid));
        }

        for invalid in [
            "",
            "   ",
            "uke:0123456789abcde",
            "uke:0123456789abcdef0",
            "uke:0123456789ABCDEF",
            "uke:zzzzzzzzzzzzzzzz",
            "cell:",
            "cell:-1",
            "cell:12a",
            "site:123",
        ] {
            merged.bts_site_key = Some(invalid.to_string());
            assert!(
                validate_values(merged.clone()).is_err(),
                "{invalid:?} must be rejected"
            );
        }
    }

    #[test]
    fn event_types_must_not_be_empty() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");
        merged.event_types.clear();
        assert!(validate_values(merged).is_err());
    }

    #[test]
    fn radius_teryt_and_frequency_bounds_are_enforced() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");

        merged.radius_meters = Some(99);
        assert!(validate_values(merged.clone()).is_err());
        merged.radius_meters = Some(500_001);
        assert!(validate_values(merged.clone()).is_err());
        merged.radius_meters = Some(100);
        assert!(validate_values(merged.clone()).is_ok());

        merged.teryt_code = Some("1".to_string());
        assert!(validate_values(merged.clone()).is_err());
        merged.teryt_code = Some("12345678".to_string());
        assert!(validate_values(merged.clone()).is_err());
        merged.teryt_code = Some("146501".to_string());
        assert!(validate_values(merged.clone()).is_ok());

        merged.freq_min_hz = Some(146_000_000);
        merged.freq_max_hz = Some(145_000_000);
        assert!(validate_values(merged.clone()).is_err());
        merged.freq_min_hz = Some(0);
        merged.freq_max_hz = None;
        assert!(validate_values(merged).is_err());
    }

    #[test]
    fn quiet_hours_and_digest_validation_enforces_pairs_ranges_timezone_and_hour() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");
        assert!(validate_values(merged.clone()).is_ok());

        merged.quiet_hours_start_min = Some(22 * 60);
        assert!(
            validate_values(merged.clone()).is_err(),
            "start without end must be rejected"
        );
        merged.quiet_hours_start_min = None;
        merged.quiet_hours_end_min = Some(7 * 60);
        assert!(
            validate_values(merged.clone()).is_err(),
            "end without start must be rejected"
        );

        merged.quiet_hours_start_min = Some(22 * 60);
        merged.quiet_hours_end_min = Some(22 * 60);
        assert!(
            validate_values(merged.clone()).is_err(),
            "equal start and end must be rejected"
        );
        merged.quiet_hours_start_min = Some(1440);
        merged.quiet_hours_end_min = Some(7 * 60);
        assert!(
            validate_values(merged.clone()).is_err(),
            "minutes above 1439 must be rejected"
        );
        merged.quiet_hours_start_min = Some(-1);
        assert!(
            validate_values(merged.clone()).is_err(),
            "negative minutes must be rejected"
        );
        merged.quiet_hours_start_min = Some(22 * 60);
        merged.quiet_hours_end_min = Some(7 * 60);
        let validated = validate_values(merged.clone()).expect("valid wrap-around window");
        assert_eq!(validated.quiet_hours_start_min, Some(22 * 60));
        assert_eq!(validated.quiet_hours_end_min, Some(7 * 60));
        assert_eq!(validated.quiet_hours_timezone, "Europe/Warsaw");

        merged.quiet_hours_timezone = "UTC".to_string();
        assert!(
            validate_values(merged.clone()).is_err(),
            "non-Warsaw timezone must be rejected"
        );
        merged.quiet_hours_timezone = " Europe/Warsaw ".to_string();
        let validated = validate_values(merged.clone()).expect("timezone is trimmed");
        assert_eq!(validated.quiet_hours_timezone, "Europe/Warsaw");

        merged.digest_hour = -1;
        assert!(validate_values(merged.clone()).is_err());
        merged.digest_hour = 24;
        assert!(validate_values(merged.clone()).is_err());
        merged.digest_hour = 0;
        assert!(validate_values(merged.clone()).is_ok());
        merged.digest_hour = 23;
        assert!(validate_values(merged).is_ok());
    }

    #[test]
    fn apply_update_preserves_or_clears_quiet_hours_and_digest_fields() {
        let existing = WatchdogRow {
            id: Uuid::nil(),
            user_id: Some(Uuid::nil()),
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: DISCORD_WEBHOOK_FOR_TESTS.to_string(),
            center_lat: Some(52.2297),
            center_lon: Some(21.0122),
            radius_meters: Some(50_000),
            teryt_code: None,
            station_id: None,
            station_name: None,
            bts_site_key: None,
            bts_operator_key: None,
            satellite_norad_id: None,
            satellite_name: None,
            satellite_min_elevation_deg: 10,
            satellite_notify_before_min: 15,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: Some(22 * 60),
            quiet_hours_end_min: Some(7 * 60),
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: true,
            digest_hour: 8,
            last_digest_at: None,
            last_fired_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let unchanged = apply_update(
            &existing,
            WatchdogUpdateRequest {
                name: None,
                channel_type: None,
                target_endpoint: None,
                center: None,
                radius_meters: None,
                teryt_code: None,
                station_id: None,
                bts_site_key: None,
                satellite_norad_id: None,
                satellite_min_elevation_deg: None,
                satellite_notify_before_min: None,
                freq_min_hz: None,
                freq_max_hz: None,
                event_types: None,
                is_active: None,
                quiet_hours_start_min: None,
                quiet_hours_end_min: None,
                quiet_hours_timezone: None,
                digest_enabled: None,
                digest_hour: None,
            },
        );
        assert_eq!(unchanged.quiet_hours_start_min, Some(22 * 60));
        assert_eq!(unchanged.quiet_hours_end_min, Some(7 * 60));
        assert!(unchanged.digest_enabled);
        assert_eq!(unchanged.digest_hour, 8);

        let cleared = apply_update(
            &existing,
            WatchdogUpdateRequest {
                name: None,
                channel_type: None,
                target_endpoint: None,
                center: None,
                radius_meters: None,
                teryt_code: None,
                station_id: None,
                bts_site_key: None,
                satellite_norad_id: None,
                satellite_min_elevation_deg: None,
                satellite_notify_before_min: None,
                freq_min_hz: None,
                freq_max_hz: None,
                event_types: None,
                is_active: None,
                quiet_hours_start_min: Some(None),
                quiet_hours_end_min: Some(None),
                quiet_hours_timezone: None,
                digest_enabled: Some(false),
                digest_hour: Some(9),
            },
        );
        assert_eq!(cleared.quiet_hours_start_min, None);
        assert_eq!(cleared.quiet_hours_end_min, None);
        assert!(!cleared.digest_enabled);
        assert_eq!(cleared.digest_hour, 9);
        assert!(
            validate_values(cleared).is_ok(),
            "clearing both quiet bounds must validate"
        );
    }

    #[test]
    fn validate_create_applies_schedule_defaults() {
        let created = validate_create(WatchdogCreateRequest {
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: DISCORD_WEBHOOK_FOR_TESTS.to_string(),
            center: Some(GeoPoint {
                lat: 52.2297,
                lon: 21.0122,
            }),
            radius_meters: Some(50_000),
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: None,
            satellite_notify_before_min: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: None,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: None,
            digest_enabled: None,
            digest_hour: None,
        })
        .expect("legacy create payload is valid");
        assert_eq!(created.quiet_hours_start_min, None);
        assert_eq!(created.quiet_hours_end_min, None);
        assert_eq!(created.quiet_hours_timezone, "Europe/Warsaw");
        assert!(!created.digest_enabled);
        assert_eq!(created.digest_hour, 8);
    }

    #[test]
    fn satellite_target_requires_exactly_satellite_pass_event_type() {
        let mut merged = values(DISCORD_WEBHOOK_FOR_TESTS, "DISCORD_WEBHOOK");
        merged.satellite_norad_id = Some(25544);
        merged.event_types.clear();
        let validated = validate_values(merged.clone()).expect("satellite target auto-adds pass");
        assert_eq!(validated.event_types, vec!["SATELLITE_PASS"]);

        merged.event_types = vec!["SATELLITE_PASS".to_string()];
        let validated = validate_values(merged.clone()).expect("already subscribed");
        assert_eq!(validated.event_types, vec!["SATELLITE_PASS"]);

        for event_types in [
            vec!["STATION_NEW".to_string()],
            vec!["STATION_NEW".to_string(), "SATELLITE_PASS".to_string()],
            vec!["SATELLITE_PASS".to_string(), "BTS_NEW".to_string()],
            vec![
                "REPEATER_NEW".to_string(),
                "SATELLITE_PASS".to_string(),
                "STATION_NEW".to_string(),
            ],
        ] {
            merged.event_types = event_types;
            let error = validate_values(merged.clone())
                .expect_err("satellite target rejects non-satellite event types");
            assert_eq!(error.code(), "satellite_target_conflict");
        }
    }

    #[test]
    fn update_target_checks_only_track_present_patch_fields() {
        let empty = WatchdogUpdateRequest {
            name: Some("renamed".to_string()),
            channel_type: None,
            target_endpoint: None,
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: None,
            satellite_notify_before_min: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: None,
            is_active: None,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: None,
            digest_enabled: None,
            digest_hour: None,
        };
        assert_eq!(
            TargetChecks::for_update(&empty),
            TargetChecks {
                station: false,
                bts_site: false,
                satellite: false
            }
        );
        let explicit_bts = WatchdogUpdateRequest {
            bts_site_key: Some(Some("uke:0123456789abcdef".to_string())),
            ..empty
        };
        assert!(TargetChecks::for_update(&explicit_bts).bts_site);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn patch_unrelated_field_succeeds_when_unchanged_bts_target_is_missing(
        pool: sqlx::PgPool,
    ) {
        let user_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, password_hash) \
             VALUES ('patch-missing-bts', 'x') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .expect("user");
        let watchdog_id: Uuid = sqlx::query_scalar(
            "INSERT INTO watchdogs
                 (user_id, name, channel_type, target_endpoint, bts_site_key, event_types)
             VALUES ($1, 'BTS watchdog', 'WEBPUSH', '', 'cell:4103', ARRAY['BTS_NEW'])
             RETURNING id",
        )
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("watchdog with missing derived BTS target");
        let state = crate::AppState::for_test_with_db(pool);
        let user = CurrentUser {
            id: user_id,
            username: "patch-missing-bts".to_string(),
            role: Role::User,
        };
        let update = |name: Option<&str>, bts: Option<Option<&str>>| WatchdogUpdateRequest {
            name: name.map(str::to_string),
            channel_type: None,
            target_endpoint: None,
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: bts.map(|value| value.map(str::to_string)),
            satellite_norad_id: None,
            satellite_min_elevation_deg: None,
            satellite_notify_before_min: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: None,
            is_active: None,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: None,
            digest_enabled: None,
            digest_hour: None,
        };

        let updated = update_watchdog(
            State(state.clone()),
            Path(watchdog_id),
            Extension(user.clone()),
            Json(update(Some("Renamed"), None)),
        )
        .await
        .expect("unrelated PATCH must ignore the vanished unchanged target")
        .0;
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.bts_site_key.as_deref(), Some("cell:4103"));

        let error = update_watchdog(
            State(state),
            Path(watchdog_id),
            Extension(user),
            Json(update(None, Some(Some("cell:9999")))),
        )
        .await
        .expect_err("explicitly-present target must be validated");
        assert_eq!(error.code(), "bts_site_not_found");
    }

    const DISCORD_WEBHOOK_FOR_TESTS: &str =
        "https://discord.com/api/webhooks/123456789012345678/token";
}
