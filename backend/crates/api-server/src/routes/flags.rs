//! Public config endpoint and admin feature flags API.
//!
//! `GET /api/v1/config` is mounted outside auth/CSRF on the public router and
//! returns only non-sensitive operational switches plus the API crate version.
//! It reads through the same 5 s per-instance flag cache as the middleware and
//! falls back to the all-disabled snapshot on database errors (still 200) so
//! the login page and maintenance screen keep working.
//!
//! `GET /api/v1/admin/flags` and `PATCH /api/v1/admin/flags/{key}` are mounted
//! under the admin router (admin role + CSRF for PATCH + automatic admin audit).
//! Unknown keys return `404 feature_flag_not_found`.

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Extension, Json, Router};

use crate::AppState;
use crate::error::ApiError;
use crate::feature_flags;
use crate::models::{CurrentUser, FlagRow, FlagsResponse, PublicConfigResponse, UpdateFlagRequest};

pub fn public_router() -> Router<AppState> {
    Router::new().route("/api/v1/config", get(public_config))
}

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/flags", get(list_flags))
        .route(
            "/api/v1/admin/flags/{key}",
            axum::routing::patch(update_flag),
        )
}

/// Public operational configuration for the SPA.
pub async fn public_config(State(state): State<AppState>) -> Json<PublicConfigResponse> {
    let snapshot = state.flags.snapshot(&state.db).await;
    Json(snapshot.into_public_config())
}

/// List all seeded feature flags with their last editor and timestamp.
pub async fn list_flags(State(state): State<AppState>) -> Result<Json<FlagsResponse>, ApiError> {
    let flags = feature_flags::list_flags(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "feature flag list failed");
            ApiError::internal("feature flags unavailable")
        })?;
    Ok(Json(FlagsResponse { flags }))
}

/// Toggle one allowlisted flag and invalidate this replica's flag cache.
pub async fn update_flag(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(key): Path<String>,
    Json(payload): Json<UpdateFlagRequest>,
) -> Result<Json<FlagRow>, ApiError> {
    if !feature_flags::is_known_flag(&key) {
        return Err(ApiError::not_found_with_code(
            "feature_flag_not_found",
            "unknown feature flag",
        ));
    }

    let updated = feature_flags::update_flag(&state.db, &key, payload.enabled, user.id)
        .await
        .map_err(|error| {
            tracing::error!(%error, flag = %key, "feature flag update failed");
            ApiError::internal("feature flag update unavailable")
        })?;

    let Some(row) = updated else {
        return Err(ApiError::not_found_with_code(
            "feature_flag_not_found",
            "unknown feature flag",
        ));
    };

    // Local invalidation makes the change visible immediately on this replica;
    // other replicas converge within FLAG_CACHE_TTL (5 s).
    state.flags.invalidate();

    Ok(Json(row))
}
