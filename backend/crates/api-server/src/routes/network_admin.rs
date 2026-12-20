//! Admin network data quality, curation, and export endpoints.
//!
//! Mounted under the admin router in `lib.rs`, so every route requires an
//! authenticated admin session, mutations require CSRF, and audit middleware
//! wraps the router. Curation create/remove additionally append explicit
//! `NETWORK_CURATION_CREATE` / `NETWORK_CURATION_REMOVE` audit rows with safe
//! ids only. Responses are `no-store` through the global middleware and never
//! expose secrets, raw payloads, or public curation reason/actor fields.

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use chrono::Utc;
use serde_json::{Value, json};

use crate::AppState;
use crate::audit::{AuditOutcome, AuditRecord, record as record_audit};
use crate::db::network_curation::{
    AUDIT_CURATION_CREATE, AUDIT_CURATION_REMOVE, AUDIT_CURATION_TARGET_TYPE, ExportDataset,
    ExportPayload, IMPORT_STATUSES, counts_object, create_curation_rule, deactivate_curation_rule,
    export_dataset, list_active_curation_rules, list_conflicts, list_import_runs, load_overview,
};
use crate::error::ApiError;
use crate::export;
use crate::models::{
    CurrentUser, NetworkAdminOverview, NetworkConflictCandidate, NetworkCurationCreateRequest,
    NetworkCurationRule, NetworkExportQuery, NetworkImportRunSummary, NetworkImportRunsQuery, Page,
};
use crate::routes::normalize;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/admin/network/overview", get(get_overview))
        .route("/api/v1/admin/network/overview", get(get_overview))
        .route("/api/admin/network/import-runs", get(get_import_runs))
        .route("/api/v1/admin/network/import-runs", get(get_import_runs))
        .route("/api/admin/network/conflicts", get(get_conflicts))
        .route("/api/v1/admin/network/conflicts", get(get_conflicts))
        .route("/api/admin/network/curation", post(create_curation))
        .route("/api/v1/admin/network/curation", post(create_curation))
        .route("/api/admin/network/rules", get(get_rules))
        .route("/api/v1/admin/network/rules", get(get_rules))
        .route("/api/admin/network/curation/{id}", delete(remove_curation))
        .route(
            "/api/v1/admin/network/curation/{id}",
            delete(remove_curation),
        )
        .route("/api/admin/network/export", get(export_network))
        .route("/api/v1/admin/network/export", get(export_network))
}

async fn get_overview(
    State(state): State<AppState>,
) -> Result<Json<NetworkAdminOverview>, ApiError> {
    Ok(Json(load_overview(&state.db).await?))
}

fn parse_import_limit(value: Option<String>) -> Result<i64, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(50);
    };
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("limit must be between 1 and 200"))?;
    if !(1..=200).contains(&parsed) {
        return Err(ApiError::bad_request("limit must be between 1 and 200"));
    }
    Ok(parsed)
}

fn parse_import_offset(value: Option<String>) -> Result<i64, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(0);
    };
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("offset must be a non-negative integer"))?;
    if parsed < 0 {
        return Err(ApiError::bad_request(
            "offset must be a non-negative integer",
        ));
    }
    Ok(parsed)
}

fn parse_source_filter(value: Option<String>, field: &str) -> Result<Option<String>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };
    let source = raw.to_ascii_uppercase();
    if source.chars().count() > 64
        || !source
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(ApiError::bad_request(format!(
            "{field} must be at most 64 letters, digits, underscore, or hyphen"
        )));
    }
    Ok(Some(source))
}

fn parse_country_filter(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let country = value.to_ascii_uppercase();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(ApiError::bad_request(
            "country must be a two-letter country code",
        ));
    }
    Ok(Some(country))
}

async fn get_import_runs(
    State(state): State<AppState>,
    Query(query): Query<NetworkImportRunsQuery>,
) -> Result<Json<Page<NetworkImportRunSummary>>, ApiError> {
    let source = parse_source_filter(query.source, "source")?;
    let status = normalize(query.status).map(|value| value.to_ascii_uppercase());
    if let Some(status) = status.as_deref()
        && !IMPORT_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(format!(
            "status must be one of {}",
            IMPORT_STATUSES.join(", ")
        )));
    }
    let limit = parse_import_limit(query.limit)?;
    let offset = parse_import_offset(query.offset)?;
    Ok(Json(
        list_import_runs(
            &state.db,
            source.as_deref(),
            status.as_deref(),
            limit,
            offset,
        )
        .await?,
    ))
}

async fn get_conflicts(
    State(state): State<AppState>,
) -> Result<Json<Vec<NetworkConflictCandidate>>, ApiError> {
    Ok(Json(list_conflicts(&state.db).await?))
}

async fn get_rules(
    State(state): State<AppState>,
) -> Result<Json<Vec<NetworkCurationRule>>, ApiError> {
    Ok(Json(list_active_curation_rules(&state.db).await?))
}

async fn create_curation(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<NetworkCurationCreateRequest>,
) -> Result<(StatusCode, Json<NetworkCurationRule>), ApiError> {
    let rule = create_curation_rule(&state.db, user.id, &payload).await?;
    record_audit(
        &state.db,
        &user,
        &AuditRecord {
            action: AUDIT_CURATION_CREATE.to_string(),
            target_type: AUDIT_CURATION_TARGET_TYPE.to_string(),
            target_id: Some(rule.id.to_string()),
            outcome: AuditOutcome::Success,
            detail: json!({
                "rule_id": rule.id,
                "curation_action": rule.action,
                "entity_type": rule.entity_type,
                "entity_id": rule.entity_id,
                "target_id": rule.target_id,
            }),
            source_ip: None,
        },
    )
    .await;
    tracing::info!(
        admin_user_id = %user.id,
        rule_id = rule.id,
        curation_action = %rule.action,
        entity_type = %rule.entity_type,
        "admin network curation rule created"
    );
    Ok((StatusCode::CREATED, Json(rule)))
}

async fn remove_curation(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<NetworkCurationRule>, ApiError> {
    let rule = deactivate_curation_rule(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("curation rule not found"))?;
    record_audit(
        &state.db,
        &user,
        &AuditRecord {
            action: AUDIT_CURATION_REMOVE.to_string(),
            target_type: AUDIT_CURATION_TARGET_TYPE.to_string(),
            target_id: Some(rule.id.to_string()),
            outcome: AuditOutcome::Success,
            detail: json!({
                "rule_id": rule.id,
                "curation_action": rule.action,
                "entity_type": rule.entity_type,
                "entity_id": rule.entity_id,
                "target_id": rule.target_id,
            }),
            source_ip: None,
        },
    )
    .await;
    tracing::info!(
        admin_user_id = %user.id,
        rule_id = rule.id,
        "admin network curation rule deactivated"
    );
    Ok(Json(rule))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    GeoJson,
}

impl ExportFormat {
    fn parse(value: Option<&str>) -> Result<Self, ApiError> {
        match value
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "csv" => Ok(Self::Csv),
            "geojson" => Ok(Self::GeoJson),
            _ => Err(ApiError::bad_request("format must be one of csv, geojson")),
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Csv => "text/csv; charset=utf-8",
            Self::GeoJson => "application/geo+json",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::GeoJson => "geojson",
        }
    }
}

fn parse_dataset(value: Option<&str>) -> Result<ExportDataset, ApiError> {
    match value.map(str::trim).unwrap_or("") {
        "" => Err(ApiError::bad_request(format!(
            "dataset must be one of {}",
            ExportDataset::VALUES
        ))),
        raw => ExportDataset::from_str(raw).ok_or_else(|| {
            ApiError::bad_request(format!("dataset must be one of {}", ExportDataset::VALUES))
        }),
    }
}

/// Percent-encodes bytes unsafe for an HTTP header value while keeping ASCII
/// text readable; license/attribution/terms headers are always ASCII-safe.
fn header_ascii(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if (0x20..=0x7e).contains(byte) && *byte != b'"' && *byte != b'\\' {
            out.push(*byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Neutralizes spreadsheet formula prefixes in untrusted text fields while
/// leaving genuine JSON numbers/booleans untouched.
fn neutralize_formula(value: &str) -> String {
    let first = value.chars().next();
    let first_non_ws = value.trim_start().chars().next();
    let dangerous = first
        .is_some_and(|character| matches!(character, '=' | '+' | '-' | '@' | '\t' | '\r'))
        || first_non_ws.is_some_and(|character| matches!(character, '=' | '+' | '-' | '@'));
    if dangerous {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

fn csv_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(value) => export::csv_field(&neutralize_formula(value)),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        other => export::csv_field(&neutralize_formula(&other.to_string())),
    }
}

fn render_csv(payload: &ExportPayload) -> String {
    let mut output = String::new();
    output.push_str(
        &payload
            .columns
            .iter()
            .map(|column| export::csv_field(column))
            .collect::<Vec<_>>()
            .join(","),
    );
    output.push('\n');
    for row in &payload.rows {
        let fields = payload
            .columns
            .iter()
            .map(|column| {
                row.properties
                    .iter()
                    .find(|(name, _)| name == column)
                    .map(|(_, value)| csv_cell(value))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(",");
        output.push_str(&fields);
        output.push('\n');
    }
    output
}

fn render_geojson(
    payload: &ExportPayload,
    dataset: ExportDataset,
    generated_at: chrono::DateTime<Utc>,
) -> Result<String, ApiError> {
    let features: Vec<Value> = payload
        .rows
        .iter()
        .map(|row| {
            let mut properties = serde_json::Map::new();
            for (key, value) in &row.properties {
                properties.insert((*key).to_string(), value.clone());
            }
            json!({
                "type": "Feature",
                "geometry": row.geometry,
                "properties": Value::Object(properties),
            })
        })
        .collect();
    let metadata = json!({
        "generated_at": generated_at,
        "dataset": dataset.as_str(),
        "source_keys": payload.source_keys,
        "license": payload.license,
        "attribution": payload.attribution,
        "terms_url": payload.terms_url,
        "notices": payload.notices,
        "counts": counts_object(payload),
    });
    serde_json::to_string(&json!({
        "type": "FeatureCollection",
        "metadata": metadata,
        "features": features,
    }))
    .map_err(|error| {
        tracing::error!(%error, "network export GeoJSON rendering failed");
        ApiError::internal("network export unavailable")
    })
}

fn header_value(name: &'static str, value: &str) -> Result<(HeaderName, HeaderValue), ApiError> {
    let encoded = header_ascii(value);
    let value = HeaderValue::from_str(&encoded)
        .map_err(|_| ApiError::internal("network export unavailable"))?;
    Ok((HeaderName::from_static(name), value))
}

async fn export_network(
    State(state): State<AppState>,
    Query(query): Query<NetworkExportQuery>,
) -> Result<Response, ApiError> {
    let dataset = parse_dataset(query.dataset.as_deref())?;
    let format = ExportFormat::parse(query.format.as_deref())?;
    let source = parse_source_filter(query.source, "source")?;
    let country = parse_country_filter(query.country)?;

    let payload = export_dataset(&state.db, dataset, source.as_deref(), country.as_deref()).await?;
    let generated_at = Utc::now();
    let body = match format {
        ExportFormat::Csv => render_csv(&payload),
        ExportFormat::GeoJson => render_geojson(&payload, dataset, generated_at)?,
    };

    let filename = format!(
        "rf-network-{}-{}.{}",
        dataset.as_str(),
        generated_at.format("%Y%m%d"),
        format.extension()
    );
    let disposition = export::content_disposition(&filename);
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(format.content_type()),
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)
            .map_err(|_| ApiError::internal("network export unavailable"))?,
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    let sources = neutralize_formula(&payload.source_keys.join(","));
    let license = neutralize_formula(payload.license.as_deref().unwrap_or(""));
    let attribution = neutralize_formula(payload.attribution.as_deref().unwrap_or(""));
    let terms_url = neutralize_formula(payload.terms_url.as_deref().unwrap_or(""));
    for (name, value) in [
        ("x-rf-network-license", license.as_str()),
        ("x-rf-network-attribution", attribution.as_str()),
        ("x-rf-network-sources", sources.as_str()),
        ("x-rf-network-terms-url", terms_url.as_str()),
    ] {
        let (header_name, header_value) = header_value(name, value)?;
        headers.insert(header_name, header_value);
    }
    Ok(response.into_response())
}
