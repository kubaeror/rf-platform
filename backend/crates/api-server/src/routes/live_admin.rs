//! Live feed administration endpoints.
//!
//! Mounted under the admin router in `lib.rs`, so every route here is
//! admin-only. The handlers only expose operational metadata; source payloads
//! and internal columns stay internal.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch};
use url::{Host, Url};
use uuid::Uuid;

use crate::AppState;
use crate::db::live::{
    self, NewWebSdr, WORKER_CATEGORIES, WORKER_DATA_CATEGORIES, WORKER_KINDS, WORKER_STATUSES,
    WebSdrChanges, WorkerDirection, WorkerEnableOutcome, WorkerFilters, WorkerOrder, WorkerSort,
};
use crate::db::mesh::{self, NewMeshOptout};
use crate::error::ApiError;
use crate::models::{
    AdminWebSdrSummary, CurrentUser, GeoPoint, MeshOptoutCreateRequest, MeshOptoutQuery,
    MeshOptoutSummary, MeshOptoutsResponse, WebSdrCreateRequest, WebSdrUpdateRequest,
    WebSdrsResponse, WorkerDetailResponse, WorkerListQuery, WorkerStatus, WorkerUpdateRequest,
    WorkersResponse,
};

const MAX_NAME_CHARS: usize = 255;
const MAX_LOCATION_NAME_CHARS: usize = 255;
const MAX_MESH_REASON_CHARS: usize = 500;
const MAX_MESH_EVIDENCE_CHARS: usize = 1000;
const MAX_MESH_NOTES_CHARS: usize = 2000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/workers", get(list_workers))
        .route(
            "/api/v1/admin/workers/{worker}",
            get(get_worker).patch(update_worker),
        )
        .route(
            "/api/v1/admin/web-sdrs",
            get(list_web_sdrs).post(create_web_sdr),
        )
        .route(
            "/api/v1/admin/web-sdrs/{id}",
            patch(update_web_sdr).delete(delete_web_sdr),
        )
        .route(
            "/api/v1/admin/mesh-optouts",
            get(list_mesh_optouts).post(create_mesh_optout),
        )
        .route(
            "/api/v1/admin/mesh-optouts/{id}",
            delete(revoke_mesh_optout),
        )
}

/// Catalog workers plus unseeded heartbeats, with filters and ordering.
pub async fn list_workers(
    State(state): State<AppState>,
    Query(query): Query<WorkerListQuery>,
) -> Result<Json<WorkersResponse>, ApiError> {
    let category = normalize_filter(query.category);
    validate_worker_filter(category.as_deref(), &WORKER_CATEGORIES, "category")?;

    let data_category = normalize_filter(query.data_category);
    validate_worker_filter(
        data_category.as_deref(),
        &WORKER_DATA_CATEGORIES,
        "data_category",
    )?;

    let kind = normalize_filter(query.kind);
    validate_worker_filter(kind.as_deref(), &WORKER_KINDS, "kind")?;

    let status = normalize_filter(query.status);
    validate_worker_filter(status.as_deref(), &WORKER_STATUSES, "status")?;

    let sort = parse_worker_sort(query.sort.as_deref())?;
    let order = parse_worker_order(query.order.as_deref())?;
    // Without a sort, `order` would silently change nothing; reject it instead
    // of returning a response that contradicts the request.
    if order.is_some() && sort.is_none() {
        return Err(ApiError::bad_request("order requires sort"));
    }

    let enabled = parse_worker_enabled(query.enabled.as_deref())?;

    let q = normalize_filter(query.q);

    let filters = WorkerFilters {
        category,
        data_category,
        kind,
        status,
        enabled,
        q,
        order: WorkerOrder::new(sort, order),
    };

    Ok(Json(live::list_workers(&state.db, &filters).await?))
}

/// One worker summary plus its newest runs.
pub async fn get_worker(
    State(state): State<AppState>,
    Path(worker): Path<String>,
) -> Result<Json<WorkerDetailResponse>, ApiError> {
    live::get_worker(&state.db, &worker)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono workera"))
}

/// Enable or disable one catalog worker.
pub async fn update_worker(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(worker): Path<String>,
    Json(payload): Json<WorkerUpdateRequest>,
) -> Result<Json<WorkerStatus>, ApiError> {
    match live::set_worker_enabled(&state.db, &worker, payload.enabled).await? {
        WorkerEnableOutcome::Updated => {}
        WorkerEnableOutcome::NotFound => {
            return Err(ApiError::not_found("nie znaleziono workera"));
        }
        WorkerEnableOutcome::SourceNotApproved => {
            return Err(ApiError::conflict(
                "worker source is not approved for enabling",
            ));
        }
    }

    // Log the audit event right after the committed update, before the
    // read-back. A read-back failure must not erase the record of a change
    // that already happened.
    tracing::info!(
        admin_user_id = %user.id,
        worker = %worker,
        enabled = payload.enabled,
        "admin worker enabled state changed"
    );

    live::get_worker_status(&state.db, &worker)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono workera"))
}

/// Every curated receiver, including inactive ones.
pub async fn list_web_sdrs(
    State(state): State<AppState>,
) -> Result<Json<WebSdrsResponse>, ApiError> {
    Ok(Json(WebSdrsResponse {
        receivers: live::list_admin_web_sdrs(&state.db).await?,
    }))
}

pub async fn create_web_sdr(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<WebSdrCreateRequest>,
) -> Result<(StatusCode, Json<AdminWebSdrSummary>), ApiError> {
    let name = validate_name(&payload.name)?;
    let url = validate_receiver_url(&payload.url, state.config.websdr_allow_private)?;
    let location = validate_location(payload.lat, payload.lon)?;
    let location_name = normalize_optional_text(
        payload.location_name,
        "nazwa lokalizacji jest za długa",
        MAX_LOCATION_NAME_CHARS,
    )?;
    let bands = normalize_optional_text(payload.bands, "opis pasm jest za długi", usize::MAX)?;
    let notes = normalize_optional_text(payload.notes, "notatki są za długie", usize::MAX)?;

    let receiver = NewWebSdr {
        name,
        url,
        location,
        location_name,
        bands,
        notes,
        created_by: user.id,
    };

    let created = live::create_web_sdr(&state.db, &receiver).await?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_web_sdr(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(payload): Json<WebSdrUpdateRequest>,
) -> Result<Json<AdminWebSdrSummary>, ApiError> {
    let name = payload
        .name
        .map(|value| validate_name(&value))
        .transpose()?;
    let url = payload
        .url
        .map(|value| validate_receiver_url(&value, state.config.websdr_allow_private))
        .transpose()?;
    let location = validate_location_update(payload.lat, payload.lon)?;
    let location_name = normalize_optional_text_update(
        payload.location_name,
        "nazwa lokalizacji jest za długa",
        MAX_LOCATION_NAME_CHARS,
    )?;
    let bands =
        normalize_optional_text_update(payload.bands, "opis pasm jest za długi", usize::MAX)?;
    let notes = normalize_optional_text_update(payload.notes, "notatki są za długie", usize::MAX)?;

    let changes = WebSdrChanges {
        name,
        url,
        location,
        location_name,
        bands,
        notes,
        is_active: payload.is_active,
    };

    if changes.is_empty() {
        return Err(ApiError::bad_request(
            "podaj co najmniej jedno pole odbiornika",
        ));
    }

    live::update_web_sdr(&state.db, id, &changes)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono odbiornika WebSDR"))
}

pub async fn delete_web_sdr(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    if live::delete_web_sdr(&state.db, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("nie znaleziono odbiornika WebSDR"))
    }
}

/// Every local mesh opt-out, including revoked rows.
pub async fn list_mesh_optouts(
    State(state): State<AppState>,
    Query(query): Query<MeshOptoutQuery>,
) -> Result<Json<MeshOptoutsResponse>, ApiError> {
    let source = normalize_filter(query.source).map(|value| value.to_ascii_uppercase());
    if source
        .as_deref()
        .is_some_and(|value| !matches!(value, "MESHTASTIC" | "MESHCORE"))
    {
        return Err(ApiError::bad_request(
            "source must be MESHTASTIC or MESHCORE",
        ));
    }
    let status = normalize_filter(query.status).map(|value| value.to_ascii_uppercase());
    if status
        .as_deref()
        .is_some_and(|value| !matches!(value, "ACTIVE" | "REVOKED"))
    {
        return Err(ApiError::bad_request("status must be ACTIVE or REVOKED"));
    }

    Ok(Json(MeshOptoutsResponse {
        optouts: mesh::list_mesh_optouts(&state.db, source.as_deref(), status.as_deref()).await?,
    }))
}

/// Add an authoritative local opt-out and purge the node immediately.
pub async fn create_mesh_optout(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<MeshOptoutCreateRequest>,
) -> Result<(StatusCode, Json<MeshOptoutSummary>), ApiError> {
    let source = payload.source.trim().to_ascii_uppercase();
    let node_id = validate_mesh_node_id(&source, &payload.node_id)?;
    let reason = normalize_optional_text(
        payload.reason,
        "powód opt-outu jest za długi",
        MAX_MESH_REASON_CHARS,
    )?;
    let evidence_url = normalize_optional_text(
        payload.evidence_url,
        "link dowodu jest za długi",
        MAX_MESH_EVIDENCE_CHARS,
    )?;
    let notes = normalize_optional_text(
        payload.notes,
        "notatki opt-outu są za długie",
        MAX_MESH_NOTES_CHARS,
    )?;
    let requested_by_hash = match normalize_filter(payload.requested_by_hash) {
        Some(value) => {
            let value = value.to_ascii_lowercase();
            if value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(ApiError::bad_request(
                    "requested_by_hash must be a SHA-256 hex digest",
                ));
            }
            Some(value)
        }
        None => None,
    };

    let created = mesh::create_mesh_optout(
        &state.db,
        &NewMeshOptout {
            source: &source,
            node_id: &node_id,
            reason: reason.as_deref(),
            evidence_url: evidence_url.as_deref(),
            notes: notes.as_deref(),
            requested_by_hash: requested_by_hash.as_deref(),
            created_by: user.id,
        },
    )
    .await?;

    tracing::info!(
        admin_user_id = %user.id,
        source = %source,
        node_id = %node_id,
        optout_id = created.id,
        "admin mesh opt-out created"
    );

    Ok((StatusCode::CREATED, Json(created)))
}

/// Revoke a local opt-out. Revocation never restores purged history.
pub async fn revoke_mesh_optout(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    mesh::revoke_mesh_optout(&state.db, id, user.id).await?;

    tracing::info!(
        admin_user_id = %user.id,
        optout_id = id,
        "admin mesh opt-out revoked"
    );

    Ok(StatusCode::NO_CONTENT)
}

/// Normalize a node id to the canonical database form for its source.
fn validate_mesh_node_id(source: &str, raw: &str) -> Result<String, ApiError> {
    let raw = raw.trim();
    match source {
        "MESHTASTIC" => {
            let hex = if let Some(hex) = raw.strip_prefix('!') {
                let hex = hex.to_ascii_lowercase();
                if hex.is_empty() || hex.len() > 8 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(ApiError::bad_request(
                        "node_id must be !{{8 hex digits}} or a decimal node number",
                    ));
                }
                format!("{hex:0>8}")
            } else {
                let native = raw.parse::<u32>().map_err(|_| {
                    ApiError::bad_request(
                        "node_id must be !{{8 hex digits}} or a decimal node number",
                    )
                })?;
                if native == 0 {
                    return Err(ApiError::bad_request("node_id must be non-zero"));
                }
                format!("{native:08x}")
            };
            let native = u32::from_str_radix(&hex, 16)
                .map_err(|_| ApiError::bad_request("node_id is not a valid Meshtastic id"))?;
            if native == 0 {
                return Err(ApiError::bad_request("node_id must be non-zero"));
            }
            Ok(format!("!{native:08x}"))
        }
        "MESHCORE" => {
            let key = raw.to_ascii_lowercase();
            if key.len() != 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(ApiError::bad_request(
                    "MeshCore node_id must be a 64-character public key",
                ));
            }
            Ok(key)
        }
        _ => Err(ApiError::bad_request(
            "source must be MESHTASTIC or MESHCORE",
        )),
    }
}

fn normalize_filter(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_worker_filter(
    value: Option<&str>,
    allowed: &[&str],
    field: &str,
) -> Result<(), ApiError> {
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

fn parse_worker_sort(value: Option<&str>) -> Result<Option<WorkerSort>, ApiError> {
    let Some(raw) = normalize_filter(value.map(str::to_string)) else {
        return Ok(None);
    };

    WorkerSort::parse(&raw)
        .map(Some)
        .ok_or_else(|| ApiError::bad_request(format!("sort must be one of {}", WorkerSort::VALUES)))
}

fn parse_worker_order(value: Option<&str>) -> Result<Option<WorkerDirection>, ApiError> {
    let Some(raw) = normalize_filter(value.map(str::to_string)) else {
        return Ok(None);
    };

    WorkerDirection::parse(&raw).map(Some).ok_or_else(|| {
        ApiError::bad_request(format!("order must be one of {}", WorkerDirection::VALUES))
    })
}

fn parse_worker_enabled(value: Option<&str>) -> Result<Option<bool>, ApiError> {
    let Some(raw) = normalize_filter(value.map(str::to_string)) else {
        return Ok(None);
    };

    match raw.as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(ApiError::bad_request("enabled must be true or false")),
    }
}

fn validate_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("nazwa nie może być pusta"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ApiError::bad_request("nazwa jest za długa"));
    }

    Ok(name.to_string())
}

fn normalize_optional_text(
    raw: Option<String>,
    too_long_message: &'static str,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max_chars {
        return Err(ApiError::bad_request(too_long_message));
    }

    Ok(Some(value.to_string()))
}

fn normalize_optional_text_update(
    raw: Option<Option<String>>,
    too_long_message: &'static str,
    max_chars: usize,
) -> Result<Option<Option<String>>, ApiError> {
    match raw {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(value)) => {
            normalize_optional_text(Some(value), too_long_message, max_chars).map(Some)
        }
    }
}

fn validate_location(lat: Option<f64>, lon: Option<f64>) -> Result<Option<GeoPoint>, ApiError> {
    match (lat, lon) {
        (None, None) => Ok(None),
        (Some(lat), Some(lon)) => validate_point(lat, lon).map(Some),
        _ => Err(ApiError::bad_request(
            "szerokość i długość geograficzna muszą być podane razem",
        )),
    }
}

fn validate_location_update(
    lat: Option<Option<f64>>,
    lon: Option<Option<f64>>,
) -> Result<Option<Option<GeoPoint>>, ApiError> {
    match (lat, lon) {
        (None, None) => Ok(None),
        (Some(None), Some(None)) => Ok(Some(None)),
        (Some(Some(lat)), Some(Some(lon))) => validate_point(lat, lon).map(Some).map(Some),
        _ => Err(ApiError::bad_request(
            "szerokość i długość geograficzna muszą być podane razem",
        )),
    }
}

fn validate_point(lat: f64, lon: f64) -> Result<GeoPoint, ApiError> {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(ApiError::bad_request(
            "szerokość geograficzna musi być liczbą skończoną z zakresu -90 do 90",
        ));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(ApiError::bad_request(
            "długość geograficzna musi być liczbą skończoną z zakresu -180 do 180",
        ));
    }

    Ok(GeoPoint { lat, lon })
}

/// Structural SSRF validation for a receiver URL.
///
/// This is the same deterministic check the worker performs before a request:
/// only http/https, and literal loopback/private/link-local/multicast/
/// unspecified hosts and `localhost` names are rejected unless the dev-only
/// `WEBSDR_ALLOW_PRIVATE` flag is set. The worker additionally resolves DNS and
/// re-validates every redirect hop at request time.
fn validate_receiver_url(raw: &str, allow_private: bool) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("URL nie może być pusty"));
    }

    let url = Url::parse(trimmed)
        .map_err(|_| ApiError::bad_request("URL musi być poprawnym adresem http lub https"))?;

    match url.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(ApiError::bad_request(format!(
                "schemat URL {scheme:?} jest niedozwolony; użyj http lub https"
            )));
        }
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::bad_request(
            "URL nie może zawierać nazwy użytkownika ani hasła",
        ));
    }

    let host = url
        .host()
        .ok_or_else(|| ApiError::bad_request("URL musi zawierać host"))?;

    if !allow_private {
        match host {
            Host::Ipv4(address) => ensure_allowed_ip(IpAddr::V4(address))?,
            Host::Ipv6(address) => ensure_allowed_ip(IpAddr::V6(address))?,
            Host::Domain(domain) => ensure_not_localhost(domain)?,
        }
    }

    // Store the parsed form: it lowercases the scheme, normalizes short-slash
    // inputs to `scheme://`, and therefore satisfies the `web_sdr_receivers_url_chk`
    // CHECK constraint.
    Ok(url.to_string())
}

fn ensure_allowed_ip(address: IpAddr) -> Result<(), ApiError> {
    if is_disallowed_ip(address) {
        return Err(ApiError::bad_request(format!(
            "host URL {address} jest niedozwolony; \
             adresy pętli zwrotnej, prywatne, link-local, multicast i nieokreślone są odrzucane"
        )));
    }

    Ok(())
}

fn ensure_not_localhost(domain: &str) -> Result<(), ApiError> {
    let domain = domain.trim_end_matches('.');
    if domain.eq_ignore_ascii_case("localhost")
        || domain.to_ascii_lowercase().ends_with(".localhost")
    {
        return Err(ApiError::bad_request(
            "host URL jest lokalny; odbiorniki localhost są odrzucane",
        ));
    }

    Ok(())
}

/// The same address categories as `live-workers`' SSRF guard.
fn is_disallowed_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_disallowed_ipv4(address),
        IpAddr::V6(address) => is_disallowed_ipv6(address),
    }
}

fn is_disallowed_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();

    address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_multicast()
        || address.is_unspecified()
        || octets[0] == 0
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        || (octets[0] == 198 && matches!(octets[1], 18 | 19))
        || octets[0] >= 240
}

fn is_disallowed_ipv6(address: Ipv6Addr) -> bool {
    if address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
    {
        return true;
    }

    if let Some(mapped) = address.to_ipv4() {
        return is_disallowed_ipv4(mapped);
    }

    let segments = address.segments();

    if segments[..6] == [0x0064, 0xff9b, 0, 0, 0, 0] {
        return is_disallowed_ipv4(embedded_ipv4(segments[6], segments[7]));
    }
    if segments[0] == 0x2002 {
        return is_disallowed_ipv4(embedded_ipv4(segments[1], segments[2]));
    }

    segments[0] == 0x2001 && segments[1] == 0x0000
}

fn embedded_ipv4(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::new((high >> 8) as u8, high as u8, (low >> 8) as u8, low as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_url_guard_rejects_blocked_targets() {
        for raw in [
            "http://127.0.0.1:8073/",
            "http://10.0.0.1/",
            "http://169.254.169.254/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://100.64.0.1/",
            "http://100.127.255.254/",
            "http://198.18.0.1/",
            "http://240.0.0.1/",
            "http://255.255.255.255/",
            "http://224.0.0.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fc00::1]/",
            "http://[fe80::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[::127.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[2002:0a00:0001::]/",
            "http://[2001:0000::1]/",
            "http://user:pass@example.test/sdr",
            "http://user@example.test/sdr",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://localhost/",
            "http://localhost./",
            "http://sdr.localhost/",
            "file:///etc/passwd",
            "ftp://example.com/receiver",
        ] {
            assert!(
                validate_receiver_url(raw, false).is_err(),
                "{raw} must be rejected"
            );
        }
    }

    #[test]
    fn receiver_url_guard_accepts_public_urls() {
        for raw in [
            "https://example.com/sdr",
            "http://example.com:8073/",
            "https://8.8.8.8/",
            "http://[2001:4860:4860::8888]/",
        ] {
            assert!(
                validate_receiver_url(raw, false).is_ok(),
                "{raw} must be accepted"
            );
        }
    }

    #[test]
    fn receiver_url_guard_returns_a_database_safe_normalized_url() {
        for (raw, expected) in [
            ("HTTP://example.com/", "http://example.com/"),
            ("HTTPS://Example.COM/sdr", "https://example.com/sdr"),
            ("http:/example.com", "http://example.com/"),
            ("http:example.com", "http://example.com/"),
            (r"http:\\example.com", "http://example.com/"),
        ] {
            assert_eq!(
                validate_receiver_url(raw, false).expect(raw),
                expected,
                "{raw} must be stored in a normalized form"
            );
        }
    }

    #[test]
    fn dev_flag_allows_private_targets_but_not_other_schemes() {
        for raw in [
            "http://127.0.0.1:8073/",
            "http://localhost:8073/",
            "http://192.168.1.20/",
        ] {
            assert!(
                validate_receiver_url(raw, true).is_ok(),
                "{raw} must be allowed with WEBSDR_ALLOW_PRIVATE"
            );
        }

        assert!(validate_receiver_url("file:///etc/passwd", true).is_err());
    }

    #[test]
    fn location_update_requires_both_coordinates_or_both_nulls() {
        assert!(
            validate_location_update(None, None)
                .expect("unchanged")
                .is_none()
        );
        assert!(
            validate_location_update(Some(None), Some(None))
                .expect("cleared")
                .is_some_and(|location| location.is_none())
        );
        assert!(
            validate_location_update(Some(Some(52.2)), Some(Some(21.0)))
                .expect("set")
                .is_some()
        );
        assert!(validate_location_update(Some(Some(52.2)), None).is_err());
        assert!(validate_location_update(None, Some(Some(21.0))).is_err());
        assert!(validate_location_update(Some(Some(91.0)), Some(Some(21.0))).is_err());
    }

    #[test]
    fn mesh_node_ids_are_normalized_and_validated() {
        assert_eq!(
            validate_mesh_node_id("MESHTASTIC", "17521700").expect("decimal"),
            "!010b5c24"
        );
        assert_eq!(
            validate_mesh_node_id("MESHTASTIC", "!010B5C24").expect("hex"),
            "!010b5c24"
        );
        assert_eq!(
            validate_mesh_node_id("MESHCORE", &"A".repeat(64)).expect("public key"),
            "a".repeat(64)
        );

        for (source, raw) in [
            ("MESHTASTIC", "0"),
            ("MESHTASTIC", "!xyz"),
            ("MESHTASTIC", "!1234567890"),
            ("MESHCORE", "abc"),
            ("MESHCORE", &"z".repeat(64)),
            ("NOPE", "!010b5c24"),
        ] {
            assert!(
                validate_mesh_node_id(source, raw).is_err(),
                "{source} {raw:?} must be rejected"
            );
        }
    }
}
