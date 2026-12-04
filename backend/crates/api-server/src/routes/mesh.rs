//! Mesh live JSON endpoints.
//!
//! Current-state only; `as_of` is rejected. The list carries a weak ETag over
//! the serialized body and `private, max-age=30`, matching the live MVT cache.

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::db::mesh::{self, MESH_ROLES, MeshFilters};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{MeshNodeDetail, MeshNodeDetailQuery, MeshNodeQuery};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

/// Mesh lists are larger than the other live feeds by design.
pub const MESH_DEFAULT_LIMIT: u32 = 500;
pub const MESH_MAX_LIMIT: u32 = 1000;
const MESH_CACHE_CONTROL: &str = "private, max-age=30";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/live/mesh-nodes", get(list_mesh_nodes))
        .route("/api/v1/live/mesh-nodes/{id}", get(get_mesh_node))
}

pub async fn list_mesh_nodes(
    State(state): State<AppState>,
    Query(query): Query<MeshNodeQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let source = normalize(query.source).map(|value| value.to_ascii_uppercase());
    if source
        .as_deref()
        .is_some_and(|value| !matches!(value, "MESHTASTIC" | "MESHCORE"))
    {
        return Err(ApiError::bad_request(
            "source must be MESHTASTIC or MESHCORE",
        ));
    }

    let role = normalize(query.role)
        .or_else(|| normalize(query.status))
        .map(|value| value.to_ascii_uppercase());
    if let Some(role) = role.as_deref()
        && !MESH_ROLES.contains(&role)
    {
        return Err(ApiError::bad_request(format!(
            "role must be one of {}",
            MESH_ROLES.join(", ")
        )));
    }

    let filters = MeshFilters {
        source,
        role,
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = mesh_pagination(query.limit, query.offset)?;

    let page = mesh::list_mesh_nodes(&state.db, &filters, page).await?;
    let body = serde_json::to_vec(&page).map_err(|error| {
        tracing::error!(%error, "mesh list serialization failed");
        ApiError::internal("mesh data unavailable")
    })?;

    let etag = format!("\"{}\"", hex::encode(Sha256::digest(&body)));
    if if_none_match(&headers, &etag) {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static(MESH_CACHE_CONTROL));
        response.headers_mut().insert(
            ETAG,
            HeaderValue::from_str(&etag).map_err(|_| ApiError::internal("mesh ETag failed"))?,
        );
        response
            .headers_mut()
            .insert(VARY, HeaderValue::from_static("Cookie"));
        return Ok(response);
    }

    let mut response = Response::new(Body::from(body));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(MESH_CACHE_CONTROL));
    response.headers_mut().insert(
        ETAG,
        HeaderValue::from_str(&etag).map_err(|_| ApiError::internal("mesh ETag failed"))?,
    );
    response
        .headers_mut()
        .insert(VARY, HeaderValue::from_static("Cookie"));

    Ok(response)
}

pub async fn get_mesh_node(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<MeshNodeDetailQuery>,
) -> Result<Json<MeshNodeDetail>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    mesh::get_mesh_node(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("mesh node not found"))
}

fn mesh_pagination(limit: Option<u32>, offset: Option<u32>) -> Result<Pagination, ApiError> {
    let limit = limit.unwrap_or(MESH_DEFAULT_LIMIT);
    if limit == 0 || limit > MESH_MAX_LIMIT {
        return Err(ApiError::bad_request(format!(
            "limit must be between 1 and {MESH_MAX_LIMIT}"
        )));
    }
    let page = pagination(Some(limit), offset);
    // `pagination` clamps to 200 for the other live lists; mesh keeps its own
    // documented bound.
    Ok(Pagination {
        limit: i64::from(limit),
        offset: page.offset,
    })
}

fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for live data",
        ));
    }

    Ok(())
}

/// Weak comparison of an `If-None-Match` header against the current ETag.
fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            value.split(',').any(|candidate| {
                let candidate = candidate.trim();
                candidate == "*" || candidate.trim_start_matches("W/") == etag
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_limit_keeps_its_own_bound() {
        assert_eq!(
            mesh_pagination(None, None).expect("default").limit,
            i64::from(MESH_DEFAULT_LIMIT)
        );
        assert_eq!(
            mesh_pagination(Some(1000), Some(10)).expect("max").offset,
            10
        );
        assert!(mesh_pagination(Some(0), None).is_err());
        assert!(mesh_pagination(Some(1001), None).is_err());
    }

    #[test]
    fn if_none_match_accepts_weak_and_wildcard_values() {
        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, "\"abc\"".parse().expect("header"));
        assert!(if_none_match(&headers, "\"abc\""));

        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, "W/\"abc\"".parse().expect("header"));
        assert!(if_none_match(&headers, "\"abc\""));

        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, "*".parse().expect("header"));
        assert!(if_none_match(&headers, "\"abc\""));

        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, "\"other\"".parse().expect("header"));
        assert!(!if_none_match(&headers, "\"abc\""));
    }
}
