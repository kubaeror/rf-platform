//! Per-user preferences API.
//!
//! Mounted under the protected router, so GET requires a session and PATCH
//! additionally requires the CSRF header. `GET` returns defaults without
//! writing a row; `PATCH` validates every supplied field before upserting and
//! returns the full preferences. Unknown JSON fields are rejected by
//! `deny_unknown_fields` (422 from the JSON extractor). Validation failures
//! use the standard API error envelope (422) with fixed safe messages that
//! never echo raw input; explicit JSON `null` is accepted only for
//! `default_map_query` (where it clears the stored value).

use axum::extract::State;
use axum::routing::get;
use axum::{Extension, Json, Router};

use crate::AppState;
use crate::db::preferences::{self, PreferencesChanges};
use crate::error::ApiError;
use crate::models::{CurrentUser, UpdatePreferencesRequest, UserPreferences};
use crate::routes::map_query_validation_error;

const ALLOWED_FREQUENCY_UNITS: [&str; 3] = ["auto", "mhz", "ghz"];
const ALLOWED_DISTANCE_UNITS: [&str; 2] = ["km", "mi"];

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/me/preferences",
        get(get_preferences).patch(update_preferences),
    )
}

/// Return the current user's preferences, synthesizing defaults without
/// writing a row when none exists.
pub async fn get_preferences(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<UserPreferences>, ApiError> {
    Ok(Json(
        preferences::get_preferences(&state.db, user.id).await?,
    ))
}

/// Validate and upsert a partial preferences update.
///
/// `default_map_query` follows the saved-map-view query rules (no leading
/// `?`, at most 2000 characters, only `MAP_SEARCH_PARAM_KEYS`, unique keys);
/// an explicit empty/whitespace string is rejected with 422 while JSON `null`
/// clears it. An empty object is a no-op that returns current preferences
/// without creating a row.
pub async fn update_preferences(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<UpdatePreferencesRequest>,
) -> Result<Json<UserPreferences>, ApiError> {
    let changes = validate_update(payload)?;

    if changes.is_empty() {
        return Ok(Json(
            preferences::get_preferences(&state.db, user.id).await?,
        ));
    }

    Ok(Json(
        preferences::update_preferences(&state.db, user.id, &changes).await?,
    ))
}

fn validate_update(payload: UpdatePreferencesRequest) -> Result<PreferencesChanges, ApiError> {
    let default_map_query = match payload.default_map_query {
        None => None,
        Some(None) => Some(None),
        Some(Some(raw)) => {
            if raw.trim().is_empty() {
                return Err(invalid_default_map_query(
                    "default_map_query must be null or a non-empty map query string",
                ));
            }
            if let Some(message) = map_query_validation_error(&raw) {
                return Err(invalid_default_map_query(message));
            }
            Some(Some(raw))
        }
    };

    let toast_enabled = match payload.toast_enabled {
        None => None,
        Some(Some(value)) => Some(value),
        Some(None) => {
            return Err(ApiError::unprocessable_with_code(
                "invalid_toast_enabled",
                "toast_enabled must be a boolean",
            ));
        }
    };

    let sound_enabled = match payload.sound_enabled {
        None => None,
        Some(Some(value)) => Some(value),
        Some(None) => {
            return Err(ApiError::unprocessable_with_code(
                "invalid_sound_enabled",
                "sound_enabled must be a boolean",
            ));
        }
    };

    let frequency_unit = match payload.frequency_unit {
        None => None,
        Some(Some(value)) if ALLOWED_FREQUENCY_UNITS.contains(&value.as_str()) => Some(value),
        Some(_) => {
            return Err(ApiError::unprocessable_with_code(
                "invalid_frequency_unit",
                "frequency_unit must be one of auto, mhz, ghz",
            ));
        }
    };

    let distance_unit = match payload.distance_unit {
        None => None,
        Some(Some(value)) if ALLOWED_DISTANCE_UNITS.contains(&value.as_str()) => Some(value),
        Some(_) => {
            return Err(ApiError::unprocessable_with_code(
                "invalid_distance_unit",
                "distance_unit must be one of km, mi",
            ));
        }
    };

    Ok(PreferencesChanges {
        toast_enabled,
        sound_enabled,
        default_map_query,
        frequency_unit,
        distance_unit,
    })
}

fn invalid_default_map_query(message: impl Into<String>) -> ApiError {
    ApiError::unprocessable_with_code("invalid_default_map_query", message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(body: serde_json::Value) -> UpdatePreferencesRequest {
        serde_json::from_value(body).expect("valid request shape")
    }

    #[test]
    fn accepts_partial_fields_and_enums() {
        let changes = validate_update(request(serde_json::json!({
            "toast_enabled": false,
            "sound_enabled": true,
            "default_map_query": "lat=52.2&lon=21.0&panel=stations",
            "frequency_unit": "ghz",
            "distance_unit": "mi"
        })))
        .expect("valid update");

        assert_eq!(changes.toast_enabled, Some(false));
        assert_eq!(changes.sound_enabled, Some(true));
        assert_eq!(
            changes.default_map_query,
            Some(Some("lat=52.2&lon=21.0&panel=stations".to_string()))
        );
        assert_eq!(changes.frequency_unit, Some("ghz".to_string()));
        assert_eq!(changes.distance_unit, Some("mi".to_string()));
    }

    #[test]
    fn explicit_null_clears_map_query_and_absent_keeps_it() {
        let cleared = validate_update(request(serde_json::json!({
            "default_map_query": null
        })))
        .expect("null clears");
        assert_eq!(cleared.default_map_query, Some(None));

        let absent = validate_update(request(serde_json::json!({
            "toast_enabled": true
        })))
        .expect("absent keeps");
        assert_eq!(absent.default_map_query, None);
    }

    #[test]
    fn rejects_invalid_map_queries_and_empty_string() {
        for query in [
            "",
            "   ",
            "?lat=1",
            "site=uke:0123456789abcdef",
            "unknown=1",
            "lat=1&lat=2",
            "=1",
            &format!("lat={}", "1".repeat(1997)),
        ] {
            let error = validate_update(request(serde_json::json!({
                "default_map_query": query
            })))
            .expect_err(query);
            assert_eq!(
                error.to_string(),
                match query {
                    "" | "   " => "default_map_query must be null or a non-empty map query string",
                    "?lat=1" => "query must not start with a leading '?'",
                    "site=uke:0123456789abcdef" | "unknown=1" | "=1" => {
                        "query parameter is not allowed"
                    }
                    "lat=1&lat=2" => "query parameters must not repeat",
                    _ => "query must be at most 2000 characters",
                }
            );
        }
    }

    #[test]
    fn accepts_2000_character_map_query_and_empty_object() {
        let exact = format!("layers={}", "ą".repeat(1993));
        assert_eq!(exact.chars().count(), 2000);
        assert!(
            validate_update(request(serde_json::json!({
                "default_map_query": exact
            })))
            .is_ok()
        );

        let empty = validate_update(request(serde_json::json!({}))).expect("empty");
        assert!(empty.is_empty());
    }

    #[test]
    fn explicit_null_is_rejected_for_non_nullable_fields() {
        for (field, code, message) in [
            (
                "toast_enabled",
                "invalid_toast_enabled",
                "toast_enabled must be a boolean",
            ),
            (
                "sound_enabled",
                "invalid_sound_enabled",
                "sound_enabled must be a boolean",
            ),
            (
                "frequency_unit",
                "invalid_frequency_unit",
                "frequency_unit must be one of auto, mhz, ghz",
            ),
            (
                "distance_unit",
                "invalid_distance_unit",
                "distance_unit must be one of km, mi",
            ),
        ] {
            let parsed: UpdatePreferencesRequest =
                serde_json::from_value(serde_json::json!({ field: null }))
                    .expect("null is a valid JSON shape");
            let error = validate_update(parsed).expect_err(field);
            assert_eq!(error.code(), code, "{field}");
            assert_eq!(error.to_string(), message, "{field}");
        }
    }

    #[test]
    fn rejects_invalid_enums_and_unknown_fields() {
        let error = validate_update(request(serde_json::json!({
            "frequency_unit": "hz"
        })))
        .expect_err("bad frequency");
        assert_eq!(
            error.to_string(),
            "frequency_unit must be one of auto, mhz, ghz"
        );

        let error = validate_update(request(serde_json::json!({
            "distance_unit": "m"
        })))
        .expect_err("bad distance");
        assert_eq!(error.to_string(), "distance_unit must be one of km, mi");

        let unknown = serde_json::from_value::<UpdatePreferencesRequest>(
            serde_json::json!({"unknown_field": true}),
        );
        assert!(unknown.is_err());
    }
}
