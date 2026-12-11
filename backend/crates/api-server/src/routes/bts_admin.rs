//! Admin BTS operator-alias endpoints.
//!
//! Mounted under the admin router, so every route here is admin-only; the
//! protected layer also enforces CSRF on mutations. The map is an override
//! over the matcher's built-in Polish MNC constants, not raw source data.
//! `DELETE` is a hard delete by contract (see `db::bts_admin`).
//!
//! D01 adds the ambiguous review queue: `GET /admin/bts/ambiguous` lists
//! gated-visible AMBIGUOUS cells with compatible candidate UKE sites, and
//! `POST /admin/bts/overrides` + `DELETE /admin/bts/overrides/{id}` manage the
//! match overrides the matcher applies on its next run. Override DELETE is a
//! soft revoke (`revoked_at`/`revoked_by`), keeping the audit trail.
//!
//! D19 adds the read-only overview: `GET /admin/bts/overview` (GET only)
//! summarises the `BTS_MATCH` source, the `bts-matcher` worker and its last
//! runs, derived counts, and active override/applied MCC 260 alias totals.

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};

use crate::AppState;
use crate::db::bts_admin::{
    self, NewMatchOverride, NewOperatorAlias, OPERATOR_KEYS, OperatorAliasChanges,
};
use crate::error::ApiError;
use crate::models::{
    BtsAmbiguousResponse, BtsMatchOverride, BtsMatchOverrideCreateRequest,
    BtsMatchOverridesResponse, BtsOperatorAlias, BtsOperatorAliasCreateRequest,
    BtsOperatorAliasUpdateRequest, BtsOperatorAliasesResponse, BtsOverviewResponse, CurrentUser,
};

const MCC_DEFAULT: i16 = 260;
const MCC_MIN: i16 = 200;
const MCC_MAX: i16 = 999;
const MNC_MIN: i16 = 0;
const MNC_MAX: i16 = 999;
const MAX_OPERATOR_NAME_CHARS: usize = 120;
const MAX_REASON_CHARS: usize = 500;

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
        .route("/api/v1/admin/bts/overview", get(get_overview))
        .route("/api/v1/admin/bts/ambiguous", get(list_ambiguous))
        .route(
            "/api/v1/admin/bts/overrides",
            get(list_overrides).post(create_override),
        )
        .route("/api/v1/admin/bts/overrides/{id}", delete(revoke_override))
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

/// The read-only BTS overview: `BTS_MATCH` source state, `bts-matcher`
/// worker/run state, derived counts, and active admin decision totals.
pub async fn get_overview(
    State(state): State<AppState>,
) -> Result<Json<BtsOverviewResponse>, ApiError> {
    Ok(Json(bts_admin::load_bts_overview(&state.db).await?))
}

/// The ambiguous review queue: gated-visible AMBIGUOUS cells and their
/// compatible candidate UKE sites.
pub async fn list_ambiguous(
    State(state): State<AppState>,
) -> Result<Json<BtsAmbiguousResponse>, ApiError> {
    Ok(Json(bts_admin::list_ambiguous_cells(&state.db).await?))
}

/// Every active match override, newest first.
pub async fn list_overrides(
    State(state): State<AppState>,
) -> Result<Json<BtsMatchOverridesResponse>, ApiError> {
    Ok(Json(BtsMatchOverridesResponse {
        overrides: bts_admin::list_active_match_overrides(&state.db).await?,
    }))
}

/// Create one active match override. Validates the cell, the action/target
/// pair, and that a `MATCH` target is a current `uke:` site compatible with
/// the cell under the matcher's operator/technology policy; the partial unique
/// index rejects a second active override for the same cell with a 409.
pub async fn create_override(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<BtsMatchOverrideCreateRequest>,
) -> Result<(StatusCode, Json<BtsMatchOverride>), ApiError> {
    let action = normalize_override_action(&payload.action)?;
    let target_site_key = match action {
        "MATCH" => Some(payload.target_site_key.as_deref().ok_or_else(|| {
            ApiError::bad_request("MATCH wymaga target_site_key (obecnego BTS uke:)")
        })?),
        "LEAVE_CELL_ONLY" => {
            if payload.target_site_key.is_some() {
                return Err(ApiError::bad_request(
                    "LEAVE_CELL_ONLY nie przyjmuje target_site_key",
                ));
            }
            None
        }
        _ => unreachable!("normalize_override_action only returns the two actions"),
    };

    let cell = bts_admin::active_opencellid_cell(&state.db, payload.cell_site_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("nie znaleziono aktywnej komórki OpenCelliD"))?;

    if let Some(target) = target_site_key {
        if !target.starts_with("uke:") {
            return Err(ApiError::bad_request(
                "target_site_key musi wskazywać obecny BTS uke:",
            ));
        }
        match bts_admin::check_match_override_target(&state.db, &cell, target).await? {
            bts_admin::MatchOverrideTarget::Compatible => {}
            bts_admin::MatchOverrideTarget::Missing => {
                return Err(ApiError::bad_request(
                    "target_site_key musi wskazywać obecny BTS uke:",
                ));
            }
            bts_admin::MatchOverrideTarget::Incompatible => {
                return Err(ApiError::bad_request(
                    "target_site_key jest niekompatybilny z komórką (operator lub technologia) — wybierz kandydata z kolejki",
                ));
            }
        }
    }

    let reason = normalize_reason(&payload.reason)?;

    let saved = bts_admin::create_match_override(
        &state.db,
        &NewMatchOverride {
            cell_site_id: payload.cell_site_id,
            action,
            target_site_key: target_site_key.map(str::to_string),
            reason,
            created_by: Some(user.id),
        },
    )
    .await?;

    tracing::info!(
        admin_user_id = %user.id,
        override_id = saved.id,
        cell_site_id = saved.cell_site_id,
        action = %saved.action,
        target_site_key = ?saved.target_site_key,
        "admin BTS match override created"
    );

    Ok((StatusCode::CREATED, Json(saved)))
}

/// Soft-revoke one active override: the row keeps its audit trail and the next
/// matcher run falls back to the automatic result.
pub async fn revoke_override(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    if !bts_admin::revoke_match_override(&state.db, id, user.id).await? {
        return Err(ApiError::not_found(
            "nie znaleziono aktywnego nadpisania BTS",
        ));
    }

    tracing::info!(
        admin_user_id = %user.id,
        override_id = id,
        "admin BTS match override revoked"
    );

    Ok(StatusCode::NO_CONTENT)
}

/// Canonicalizes the override action and rejects anything the matcher does not
/// understand.
fn normalize_override_action(raw: &str) -> Result<&'static str, ApiError> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "MATCH" => Ok("MATCH"),
        "LEAVE_CELL_ONLY" => Ok("LEAVE_CELL_ONLY"),
        _ => Err(ApiError::bad_request(
            "action musi być MATCH lub LEAVE_CELL_ONLY",
        )),
    }
}

/// A short, non-empty reason is mandatory for every override decision.
fn normalize_reason(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("podaj krótkie uzasadnienie"));
    }
    if trimmed.chars().count() > MAX_REASON_CHARS {
        return Err(ApiError::bad_request(format!(
            "uzasadnienie może mieć najwyżej {MAX_REASON_CHARS} znaków"
        )));
    }
    Ok(trimmed.to_string())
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
    use super::{
        normalize_operator_key, normalize_operator_name, normalize_override_action,
        normalize_reason, validate_mcc, validate_mnc,
    };

    #[test]
    fn override_actions_are_uppercased_and_allowlisted() {
        assert_eq!(normalize_override_action("MATCH").expect("match"), "MATCH");
        assert_eq!(
            normalize_override_action(" leave_cell_only ").expect("leave"),
            "LEAVE_CELL_ONLY"
        );
        for action in ["UNKNOWN", "leave", ""] {
            assert!(
                normalize_override_action(action).is_err(),
                "unsupported action {action:?} must be rejected"
            );
        }
    }

    #[test]
    fn override_reasons_are_trimmed_required_and_bounded() {
        assert_eq!(normalize_reason("  korekta  ").expect("reason"), "korekta");
        assert!(
            normalize_reason("   ").is_err(),
            "a blank reason is rejected"
        );
        assert!(
            normalize_reason(&"x".repeat(501)).is_err(),
            "an over-long reason must be rejected"
        );
        assert_eq!(
            normalize_reason(&"x".repeat(500)).expect("500 chars"),
            "x".repeat(500)
        );
    }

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
