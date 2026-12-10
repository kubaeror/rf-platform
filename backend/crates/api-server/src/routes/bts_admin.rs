//! Admin BTS operator-alias endpoints.
//!
//! Mounted under the admin router, so every route here is admin-only; the
//! protected layer also enforces CSRF on mutations. The map is an override
//! over the matcher's built-in Polish MNC constants, not raw source data.
//! `DELETE` is a hard delete by contract (see `db::bts_admin`).

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;

use crate::AppState;
use crate::db::bts_admin::{self, NewOperatorAlias, OPERATOR_KEYS, OperatorAliasChanges};
use crate::error::ApiError;
use crate::models::{
    BtsOperatorAlias, BtsOperatorAliasCreateRequest, BtsOperatorAliasUpdateRequest,
    BtsOperatorAliasesResponse, CurrentUser,
};

const MCC_DEFAULT: i16 = 260;
const MCC_MIN: i16 = 200;
const MCC_MAX: i16 = 999;
const MNC_MIN: i16 = 0;
const MNC_MAX: i16 = 999;
const MAX_OPERATOR_NAME_CHARS: usize = 120;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/bts/operator-aliases",
            get(list_operator_aliases).post(create_operator_alias),
        )
        .route(
            "/api/v1/admin/bts/operator-aliases/{mcc}/{mnc}",
            axum::routing::patch(update_operator_alias).delete(delete_operator_alias),
        )
}

/// Every alias, active or inactive, so admins can re-enable a deactivated row.
pub async fn list_operator_aliases(
    State(state): State<AppState>,
) -> Result<Json<BtsOperatorAliasesResponse>, ApiError> {
    Ok(Json(BtsOperatorAliasesResponse {
        aliases: bts_admin::list_operator_aliases(&state.db).await?,
    }))
}

/// Create a new alias or replace the existing `(mcc, mnc)` mapping.
pub async fn create_operator_alias(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<BtsOperatorAliasCreateRequest>,
) -> Result<(StatusCode, Json<BtsOperatorAlias>), ApiError> {
    let mcc = payload.mcc.unwrap_or(MCC_DEFAULT);
    validate_mcc(mcc)?;
    validate_mnc(payload.mnc)?;
    let operator_key = normalize_operator_key(&payload.operator_key)?;
    let operator_name = normalize_operator_name(payload.operator_name)?;

    let alias = NewOperatorAlias {
        mcc,
        mnc: payload.mnc,
        operator_key,
        operator_name,
        is_active: payload.is_active.unwrap_or(true),
        created_by: Some(user.id),
    };
    let saved = bts_admin::upsert_operator_alias(&state.db, &alias).await?;

    tracing::info!(
        admin_user_id = %user.id,
        mcc = saved.mcc,
        mnc = saved.mnc,
        operator_key = %saved.operator_key,
        is_active = saved.is_active,
        "admin BTS operator alias upserted"
    );

    Ok((StatusCode::CREATED, Json(saved)))
}

/// Update one alias. `operator_name: null` clears the optional label.
pub async fn update_operator_alias(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path((mcc, mnc)): Path<(i16, i16)>,
    Json(payload): Json<BtsOperatorAliasUpdateRequest>,
) -> Result<Json<BtsOperatorAlias>, ApiError> {
    validate_mcc(mcc)?;
    validate_mnc(mnc)?;

    let operator_key = payload
        .operator_key
        .map(|value| normalize_operator_key(&value))
        .transpose()?;
    let operator_name = normalize_operator_name_update(payload.operator_name)?;
    let changes = OperatorAliasChanges {
        operator_key,
        operator_name,
        is_active: payload.is_active,
    };

    if changes.is_empty() {
        return Err(ApiError::bad_request(
            "podaj co najmniej jedno pole aliasu MNC",
        ));
    }

    let updated = bts_admin::update_operator_alias(&state.db, mcc, mnc, &changes)
        .await?
        .ok_or_else(|| ApiError::not_found("nie znaleziono aliasu MNC"))?;

    tracing::info!(
        admin_user_id = %user.id,
        mcc,
        mnc,
        operator_key = %updated.operator_key,
        is_active = updated.is_active,
        "admin BTS operator alias updated"
    );

    Ok(Json(updated))
}

/// Hard-delete one alias. The next matcher run falls back to the built-in map.
pub async fn delete_operator_alias(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path((mcc, mnc)): Path<(i16, i16)>,
) -> Result<StatusCode, ApiError> {
    validate_mcc(mcc)?;
    validate_mnc(mnc)?;

    if !bts_admin::delete_operator_alias(&state.db, mcc, mnc).await? {
        return Err(ApiError::not_found("nie znaleziono aliasu MNC"));
    }

    tracing::info!(
        admin_user_id = %user.id,
        mcc,
        mnc,
        "admin BTS operator alias deleted"
    );

    Ok(StatusCode::NO_CONTENT)
}

fn validate_mcc(mcc: i16) -> Result<(), ApiError> {
    if (MCC_MIN..=MCC_MAX).contains(&mcc) {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "MCC musi być liczbą od {MCC_MIN} do {MCC_MAX}."
        )))
    }
}

fn validate_mnc(mnc: i16) -> Result<(), ApiError> {
    if (MNC_MIN..=MNC_MAX).contains(&mnc) {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "MNC musi być liczbą od {MNC_MIN} do {MNC_MAX}."
        )))
    }
}

/// Canonicalizes the operator key and rejects every key the matcher does not
/// know, including `unknown`.
fn normalize_operator_key(raw: &str) -> Result<String, ApiError> {
    let key = raw.trim().to_ascii_lowercase();
    if OPERATOR_KEYS.contains(&key.as_str()) {
        Ok(key)
    } else {
        Err(ApiError::bad_request(format!(
            "operator_key musi być jednym z: {}",
            OPERATOR_KEYS.join(", ")
        )))
    }
}

fn normalize_operator_name(raw: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_OPERATOR_NAME_CHARS {
        return Err(ApiError::bad_request(format!(
            "nazwa operatora może mieć najwyżej {MAX_OPERATOR_NAME_CHARS} znaków"
        )));
    }

    Ok(Some(trimmed.to_string()))
}

/// Maps a PATCH double option to the stored value: omitted leaves the name,
/// `null` and an empty string clear it.
fn normalize_operator_name_update(
    raw: Option<Option<String>>,
) -> Result<Option<Option<String>>, ApiError> {
    match raw {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(value)) => Ok(Some(normalize_operator_name(Some(value))?)),
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_operator_key, normalize_operator_name, validate_mcc, validate_mnc};

    #[test]
    fn operator_keys_are_lowercased_and_allowlisted() {
        assert_eq!(
            normalize_operator_key(" ORANGE ").expect("orange"),
            "orange"
        );
        assert_eq!(
            normalize_operator_key("T-Mobile").expect("t-mobile"),
            "t-mobile"
        );
        for key in ["unknown", "nokia", ""] {
            assert!(
                normalize_operator_key(key).is_err(),
                "unsupported key {key:?} must be rejected"
            );
        }
    }

    #[test]
    fn mcc_and_mnc_ranges_match_the_admin_contract() {
        assert!(validate_mcc(260).is_ok());
        assert!(validate_mcc(199).is_err());
        assert!(validate_mcc(1000).is_err());
        assert!(validate_mnc(0).is_ok());
        assert!(validate_mnc(999).is_ok());
        assert!(validate_mnc(-1).is_err());
        assert!(validate_mnc(1000).is_err());
    }

    #[test]
    fn operator_names_are_trimmed_optional_and_bounded() {
        assert_eq!(
            normalize_operator_name(Some("  Orange  ".to_string())).expect("name"),
            Some("Orange".to_string())
        );
        assert_eq!(
            normalize_operator_name(Some("   ".to_string())).expect("blank"),
            None
        );
        assert_eq!(normalize_operator_name(None).expect("absent"), None);
        assert!(
            normalize_operator_name(Some("x".repeat(121))).is_err(),
            "an over-long name must be rejected"
        );
    }
}
