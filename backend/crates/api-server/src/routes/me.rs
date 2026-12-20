//! Personal saved map views and user favorites endpoints.
//!
//! Every route is mounted under the protected router, so it requires a
//! session and mutations require the CSRF header. Rows are owned by the
//! current user; another user's view id is a 404 and favorites are keyed by
//! `(user_id, entity_type, entity_key)`. JSON responses are `no-store`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Extension, Json, Router};
use uuid::Uuid;

use crate::AppState;
use crate::db::me::{self, FavoriteEntityType};
use crate::error::ApiError;
use crate::models::{
    CreateSavedMapViewRequest, CurrentUser, FavoriteItem, FavoritesQuery, FavoritesResponse,
    SavedMapView, SavedMapViewsResponse, UpdateSavedMapViewRequest,
};

const MAX_VIEW_NAME_CHARS: usize = 80;
const MAX_ENTITY_KEY_CHARS: usize = 128;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/me/map-views",
            get(list_map_views).post(create_map_view),
        )
        .route(
            "/api/v1/me/map-views/{id}",
            axum::routing::patch(update_map_view).delete(delete_map_view),
        )
        .route("/api/v1/me/favorites", get(list_favorites))
        .route(
            "/api/v1/me/favorites/{entity_type}/{entity_key}",
            put(add_favorite).delete(remove_favorite),
        )
}

pub async fn list_map_views(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<SavedMapViewsResponse>, ApiError> {
    Ok(Json(SavedMapViewsResponse {
        items: me::list_map_views(&state.db, user.id).await?,
    }))
}

pub async fn create_map_view(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<CreateSavedMapViewRequest>,
) -> Result<(StatusCode, Json<SavedMapView>), ApiError> {
    let name = validate_view_name(&payload.name)?;
    let query = validate_view_query(&payload.query)?;
    let view = me::create_map_view(&state.db, user.id, &name, &query).await?;

    tracing::info!(
        user_id = %user.id,
        map_view_id = %view.id,
        "saved map view created"
    );

    Ok((StatusCode::CREATED, Json(view)))
}

pub async fn update_map_view(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateSavedMapViewRequest>,
) -> Result<Json<SavedMapView>, ApiError> {
    let (name, query) = validate_view_update(payload)?;
    let updated = me::update_map_view(&state.db, user.id, id, name.as_deref(), query.as_deref())
        .await?
        .ok_or_else(|| ApiError::not_found_with_code("map_view_not_found", "map view not found"))?;

    Ok(Json(updated))
}

pub async fn delete_map_view(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    if !me::delete_map_view(&state.db, user.id, id).await? {
        return Err(ApiError::not_found_with_code(
            "map_view_not_found",
            "map view not found",
        ));
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_favorites(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<FavoritesQuery>,
) -> Result<Json<FavoritesResponse>, ApiError> {
    let entity_type = query
        .entity_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(parse_entity_type)
        .transpose()?;

    Ok(Json(FavoritesResponse {
        items: me::list_favorites(&state.db, user.id, entity_type).await?,
    }))
}

pub async fn add_favorite(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path((entity_type, entity_key)): Path<(String, String)>,
) -> Result<(StatusCode, Json<FavoriteItem>), ApiError> {
    let entity_type = parse_entity_type(&entity_type)?;
    let entity_key = validate_entity_key(entity_type, &entity_key)?;
    let (item, created) = me::add_favorite(&state.db, user.id, entity_type, &entity_key).await?;

    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(item)))
}

pub async fn remove_favorite(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path((entity_type, entity_key)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let entity_type = parse_entity_type(&entity_type)?;
    let entity_key = validate_entity_key(entity_type, &entity_key)?;
    me::remove_favorite(&state.db, user.id, entity_type, &entity_key).await?;

    Ok(StatusCode::NO_CONTENT)
}

fn validate_view_name(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    let length = trimmed.chars().count();
    if length == 0 || length > MAX_VIEW_NAME_CHARS {
        return Err(ApiError::unprocessable_with_code(
            "invalid_view_name",
            format!("name must be 1 to {MAX_VIEW_NAME_CHARS} characters"),
        ));
    }

    Ok(trimmed.to_string())
}

fn invalid_view_query(message: impl Into<String>) -> ApiError {
    ApiError::unprocessable_with_code("invalid_view_query", message)
}

fn validate_view_query(raw: &str) -> Result<String, ApiError> {
    if let Some(message) = super::map_query_validation_error(raw) {
        return Err(invalid_view_query(message));
    }

    Ok(raw.to_string())
}

fn validate_view_update(
    payload: UpdateSavedMapViewRequest,
) -> Result<(Option<String>, Option<String>), ApiError> {
    if payload.name.is_none() && payload.query.is_none() {
        return Err(ApiError::unprocessable_with_code(
            "invalid_view_update",
            "at least one of name or query is required",
        ));
    }

    let name = payload
        .name
        .map(|name| validate_view_name(&name))
        .transpose()?;
    let query = payload
        .query
        .map(|query| validate_view_query(&query))
        .transpose()?;

    Ok((name, query))
}

fn parse_entity_type(raw: &str) -> Result<FavoriteEntityType, ApiError> {
    FavoriteEntityType::parse(raw).ok_or_else(|| {
        ApiError::unprocessable_with_code(
            "invalid_entity_type",
            "entity_type must be one of STATION, BTS_SITE, REPEATER, NETWORK_CITY, NETWORK_ROUTE, NETWORK_IXP, NETWORK_ASN, NETWORK_LANDING, NETWORK_FACILITY",
        )
    })
}

fn validate_entity_key(entity_type: FavoriteEntityType, raw: &str) -> Result<String, ApiError> {
    let length = raw.chars().count();
    if length == 0 || length > MAX_ENTITY_KEY_CHARS {
        return Err(invalid_favorite_key());
    }

    match entity_type {
        FavoriteEntityType::Station | FavoriteEntityType::Repeater => Uuid::parse_str(raw)
            .map(|id| id.to_string())
            .map_err(|_| invalid_favorite_key()),
        FavoriteEntityType::BtsSite if valid_site_key(raw) => Ok(raw.to_string()),
        FavoriteEntityType::BtsSite => Err(invalid_favorite_key()),
        FavoriteEntityType::NetworkCity
        | FavoriteEntityType::NetworkRoute
        | FavoriteEntityType::NetworkIxp
        | FavoriteEntityType::NetworkAsn
        | FavoriteEntityType::NetworkLanding
        | FavoriteEntityType::NetworkFacility => raw
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .map(|id| id.to_string())
            .ok_or_else(invalid_favorite_key),
    }
}

fn invalid_favorite_key() -> ApiError {
    ApiError::unprocessable_with_code(
        "invalid_favorite_entity_key",
        "entity_key is invalid for this entity_type",
    )
}

/// Mirrors the BTS site key shape used by the BTS API and migration 0040.
fn valid_site_key(value: &str) -> bool {
    if let Some(hex) = value.strip_prefix("uke:") {
        return hex.len() == 16
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    }

    value.strip_prefix("cell:").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_name_trims_and_counts_characters() {
        assert_eq!(validate_view_name("  Domowy  ").expect("trim"), "Domowy");
        assert_eq!(
            validate_view_name(&"ą".repeat(80)).expect("80 chars"),
            "ą".repeat(80)
        );

        for invalid in ["", "   ", "\t\n", &"a".repeat(81)] {
            let error = validate_view_name(invalid).expect_err("invalid name");
            assert_eq!(error.to_string(), "name must be 1 to 80 characters");
        }
    }

    #[test]
    fn view_query_accepts_only_the_map_search_allowlist() {
        assert_eq!(validate_view_query("").expect("empty"), "");
        let all = "as_of=2026-01-01&panel=stations&panel_closed=1&station=abc&live=1&bts=uke:0123456789abcdef&lat=52.2&lon=21.0&z=12&layers=stations,links";
        assert_eq!(validate_view_query(all).expect("all keys"), all);

        for invalid in [
            "?lat=1",
            "site=uke:0123456789abcdef",
            "unknown=1",
            "lat=1&lat=2",
            "lat=1&%6cat=2",
            "lat=1&panel=stations&lat=2",
        ] {
            assert!(validate_view_query(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn view_query_enforces_char_length_not_bytes() {
        let exact = format!("layers={}", "ą".repeat(1993));
        assert_eq!(exact.chars().count(), 2000);
        assert!(validate_view_query(&exact).is_ok());

        let too_long = format!("lat={}", "1".repeat(1997));
        assert_eq!(too_long.chars().count(), 2001);
        assert!(validate_view_query(&too_long).is_err());
    }

    #[test]
    fn view_update_requires_at_least_one_field() {
        let error = validate_view_update(UpdateSavedMapViewRequest {
            name: None,
            query: None,
        })
        .expect_err("empty update");
        assert_eq!(
            error.to_string(),
            "at least one of name or query is required"
        );

        let (name, query) = validate_view_update(UpdateSavedMapViewRequest {
            name: Some("  Nowy  ".to_string()),
            query: None,
        })
        .expect("name only");
        assert_eq!(name.as_deref(), Some("Nowy"));
        assert!(query.is_none());

        assert!(
            validate_view_update(UpdateSavedMapViewRequest {
                name: None,
                query: Some("?lat=1".to_string()),
            })
            .is_err()
        );
    }

    #[test]
    fn entity_type_is_exact_allowlist() {
        for (valid, expected) in [
            ("STATION", FavoriteEntityType::Station),
            ("BTS_SITE", FavoriteEntityType::BtsSite),
            ("REPEATER", FavoriteEntityType::Repeater),
            ("NETWORK_CITY", FavoriteEntityType::NetworkCity),
            ("NETWORK_ROUTE", FavoriteEntityType::NetworkRoute),
            ("NETWORK_IXP", FavoriteEntityType::NetworkIxp),
            ("NETWORK_ASN", FavoriteEntityType::NetworkAsn),
            ("NETWORK_LANDING", FavoriteEntityType::NetworkLanding),
            ("NETWORK_FACILITY", FavoriteEntityType::NetworkFacility),
        ] {
            assert_eq!(parse_entity_type(valid).expect("valid"), expected);
        }
        for invalid in ["", "station", "Station", "CHANNEL", "BTS", "OTHER"] {
            assert!(parse_entity_type(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn entity_key_validates_and_canonicalizes_uuid() {
        let id = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("uuid");
        let upper = id.to_string().to_uppercase();
        for entity_type in [FavoriteEntityType::Station, FavoriteEntityType::Repeater] {
            assert_eq!(
                validate_entity_key(entity_type, &upper).expect("uuid"),
                id.to_string()
            );
            for invalid in ["", "not-a-uuid", "11111111-1111-4111-8111-11111111111"] {
                assert!(
                    validate_entity_key(entity_type, invalid).is_err(),
                    "{invalid}"
                );
            }
        }
    }

    #[test]
    fn entity_key_checks_network_numeric_ids() {
        for entity_type in [
            FavoriteEntityType::NetworkCity,
            FavoriteEntityType::NetworkRoute,
            FavoriteEntityType::NetworkIxp,
            FavoriteEntityType::NetworkAsn,
            FavoriteEntityType::NetworkLanding,
            FavoriteEntityType::NetworkFacility,
        ] {
            assert_eq!(
                validate_entity_key(entity_type, "42").expect("numeric id"),
                "42"
            );
            assert_eq!(
                validate_entity_key(entity_type, "0042").expect("canonical numeric id"),
                "42"
            );
            for invalid in ["", "0", "-1", "abc", "1.5", "1/2", &"9".repeat(129)] {
                assert!(
                    validate_entity_key(entity_type, invalid).is_err(),
                    "{entity_type:?} {invalid}"
                );
            }
        }
    }

    #[test]
    fn entity_key_checks_bts_site_shape() {
        for valid in [
            "uke:0123456789abcdef",
            "uke:ffffffffffffffff",
            "cell:0",
            "cell:4103",
        ] {
            assert_eq!(
                validate_entity_key(FavoriteEntityType::BtsSite, valid).expect("site key"),
                valid
            );
        }

        let too_long = format!("cell:{}", "1".repeat(124));
        assert_eq!(too_long.chars().count(), 129);
        for invalid in [
            "",
            "bad",
            "uke:0123456789ABCDEF",
            "uke:0123456789abcde",
            "uke:0123456789abcdef0",
            "uke:",
            "cell:",
            "cell:abc",
            "cell:-1",
            "office:1",
            too_long.as_str(),
        ] {
            assert!(
                validate_entity_key(FavoriteEntityType::BtsSite, invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
