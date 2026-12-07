//! Admin source-catalog endpoints.
//!
//! Mounted under the admin router, so every route here is admin-only. The
//! response exposes the API-key environment variable name, never its value.

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::sources::{
    self, SOURCE_ACQUISITION_MODES, SOURCE_AUTH_MODES, SOURCE_CATEGORIES, SOURCE_LICENSE_STATUSES,
    SourceDirection, SourceEnableOutcome, SourceFilters, SourceOrder, SourceSort,
};
use crate::error::ApiError;
use crate::models::{
    CurrentUser, SourceListQuery, SourceStatus, SourceUpdateRequest, SourcesResponse,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/sources", get(list_sources))
        .route(
            "/api/v1/admin/sources/{key}",
            get(get_source).patch(update_source),
        )
}

/// Every curated source with filters and allowlisted ordering.
pub async fn list_sources(
    State(state): State<AppState>,
    Query(query): Query<SourceListQuery>,
) -> Result<Json<SourcesResponse>, ApiError> {
    let category = normalize(query.category);
    validate_filter(category.as_deref(), &SOURCE_CATEGORIES, "category")?;

    let auth_mode = normalize(query.auth_mode);
    validate_filter(auth_mode.as_deref(), &SOURCE_AUTH_MODES, "auth_mode")?;

    let acquisition_mode = normalize(query.acquisition_mode);
    validate_filter(
        acquisition_mode.as_deref(),
        &SOURCE_ACQUISITION_MODES,
        "acquisition_mode",
    )?;

    let license_status = normalize(query.license_status);
    validate_filter(
        license_status.as_deref(),
        &SOURCE_LICENSE_STATUSES,
        "license_status",
    )?;

    let key_free = parse_bool(query.key_free.as_deref(), "key_free")?;
    let enabled = parse_bool(query.enabled.as_deref(), "enabled")?;
    let stale = parse_bool(query.stale.as_deref(), "stale")?;

    let sort = parse_sort(query.sort.as_deref())?;
    let order = parse_order(query.order.as_deref())?;
    // Without a sort, `order` would silently change nothing; reject it instead
    // of returning a response that contradicts the request.
    if order.is_some() && sort.is_none() {
        return Err(ApiError::bad_request("order requires sort"));
    }

    let filters = SourceFilters {
        category,
        auth_mode,
        acquisition_mode,
        key_free,
        license_status,
        enabled,
        stale,
        q: normalize(query.q),
        order: SourceOrder::new(sort, order),
    };

    Ok(Json(sources::list_sources(&state.db, &filters).await?))
}

/// One curated source with its runtime state.
pub async fn get_source(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<SourceStatus>, ApiError> {
    sources::get_source(&state.db, &key)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono źródła"))
}

/// Enable or disable one curated source.
pub async fn update_source(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(key): Path<String>,
    Json(payload): Json<SourceUpdateRequest>,
) -> Result<Json<SourceStatus>, ApiError> {
    match sources::set_source_enabled(&state.db, &key, payload.enabled).await? {
        SourceEnableOutcome::Updated => {}
        SourceEnableOutcome::NotFound => {
            return Err(ApiError::not_found("nie znaleziono źródła"));
        }
        SourceEnableOutcome::NotApproved => {
            return Err(ApiError::conflict(
                "źródło nie ma zatwierdzonej licencji lub nie jest darmowe",
            ));
        }
    }

    // Log the audit event right after the committed update, before the
    // read-back. A read-back failure must not erase the record of a change
    // that already happened.
    tracing::info!(
        admin_user_id = %user.id,
        source = %key,
        enabled = payload.enabled,
        "admin source enabled state changed"
    );

    sources::get_source(&state.db, &key)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono źródła"))
}

fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_filter(value: Option<&str>, allowed: &[&str], field: &str) -> Result<(), ApiError> {
    let Some(value) = value else {
        return Ok(());
    };

    if !allowed.contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{field} must be one of {}",
            allowed.join(", ")
        )));
    }

    Ok(())
}

fn parse_bool(value: Option<&str>, field: &str) -> Result<Option<bool>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    match raw {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(ApiError::bad_request(format!(
            "{field} must be true or false"
        ))),
    }
}

fn parse_sort(value: Option<&str>) -> Result<Option<SourceSort>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    SourceSort::parse(raw)
        .map(Some)
        .ok_or_else(|| ApiError::bad_request(format!("sort must be one of {}", SourceSort::VALUES)))
}

fn parse_order(value: Option<&str>) -> Result<Option<SourceDirection>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    SourceDirection::parse(raw).map(Some).ok_or_else(|| {
        ApiError::bad_request(format!("order must be one of {}", SourceDirection::VALUES))
    })
}
