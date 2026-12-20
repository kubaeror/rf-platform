//! Wave 7 current-only, source-gated logical routing JSON endpoints.
//!
//! `GET /api/infra/v1/network/asns`, `/asns/{asn}`, `/prefixes`, `/peering`
//! and `/api/v1/analytics/network/routing` are authenticated, reject `as_of`
//! with the shared current-data message, validate every filter before calling
//! `db::network_routing`, never require CSRF for GET, and keep JSON responses
//! `Cache-Control: no-store`. The routing layer is a logical BGP topology; no
//! physical path, capacity, peer IP, next-hop or raw AS path is exposed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_routing::{
    self, AsnFilters, LOGICAL_NOTICE, PeeringFilters, PrefixFilters, RELATIONSHIP_VALUES,
    RPKI_STATUS_VALUES,
};
use crate::error::ApiError;
use crate::models::{
    NetworkAsnDetail, NetworkAsnDetailQuery, NetworkAsnSummary, NetworkAsnsQuery,
    NetworkPeeringEdgeSummary, NetworkPeeringQuery, NetworkPrefixSummary, NetworkPrefixesQuery,
    NetworkRoutingAnalyticsQuery, NetworkRoutingAnalyticsResponse, NetworkRoutingPage,
};
use crate::routes::{normalize, pagination};

use super::network_routes::{parse_country, reject_as_of};

const MAX_Q_CHARS: usize = 120;
const MIN_ASN: i64 = 1;
const MAX_ASN: i64 = 4_294_967_295;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/asns", get(list_asns))
        .route("/api/infra/v1/network/asns/{asn}", get(get_asn))
        .route("/api/infra/v1/network/prefixes", get(list_prefixes))
        .route("/api/infra/v1/network/peering", get(list_peering))
        .route(
            "/api/v1/analytics/network/routing",
            get(get_routing_analytics),
        )
}

fn parse_bool_flag(field: &str, value: Option<String>) -> Result<Option<bool>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_lowercase().as_str() {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            _ => Err(ApiError::bad_request(format!(
                "{field} must be one of true, false"
            ))),
        },
        None => Ok(None),
    }
}

fn parse_relationship(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_uppercase().as_str() {
            "UPSTREAM" => Ok(Some("UPSTREAM".to_string())),
            "DOWNSTREAM" => Ok(Some("DOWNSTREAM".to_string())),
            "PEER" => Ok(Some("PEER".to_string())),
            "UNKNOWN" => Ok(Some("UNKNOWN".to_string())),
            _ => Err(ApiError::bad_request(format!(
                "relationship must be one of {RELATIONSHIP_VALUES}"
            ))),
        },
        None => Ok(None),
    }
}

fn parse_rpki_status(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_uppercase().as_str() {
            "VALID" => Ok(Some("VALID".to_string())),
            "INVALID" => Ok(Some("INVALID".to_string())),
            "UNKNOWN" => Ok(Some("UNKNOWN".to_string())),
            _ => Err(ApiError::bad_request(format!(
                "rpki_status must be one of {RPKI_STATUS_VALUES}"
            ))),
        },
        None => Ok(None),
    }
}

fn parse_asn_value(field: &str, value: i64) -> Result<i64, ApiError> {
    if !(MIN_ASN..=MAX_ASN).contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{field} must be between {MIN_ASN} and {MAX_ASN}"
        )));
    }
    Ok(value)
}

fn parse_asn_option(field: &str, value: Option<i64>) -> Result<Option<i64>, ApiError> {
    value.map(|asn| parse_asn_value(field, asn)).transpose()
}

fn parse_asn_path(raw: &str) -> Result<i64, ApiError> {
    let asn = raw.trim().parse::<i64>().map_err(|_| {
        ApiError::bad_request(format!("asn must be between {MIN_ASN} and {MAX_ASN}"))
    })?;
    parse_asn_value("asn", asn)
}

fn parse_q(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_Q_CHARS {
        return Err(ApiError::bad_request(format!(
            "q must be at most {MAX_Q_CHARS} characters"
        )));
    }
    Ok(Some(value))
}

fn invalid_prefix_error() -> ApiError {
    ApiError::bad_request("prefix must be a valid IPv4 or IPv6 CIDR prefix")
}

/// Validates an IPv4/IPv6 CIDR prefix (or bare address as /32 or /128) and
/// returns its canonical network form so it is bound as `$n::text::cidr` and
/// never interpolated into SQL or matched with `LIKE`.
fn parse_prefix(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let (address_part, length_part) = match value.split_once('/') {
        Some((address, length)) => (address, Some(length)),
        None => (value.as_str(), None),
    };
    if address_part.is_empty() || address_part.trim() != address_part {
        return Err(invalid_prefix_error());
    }
    let address = address_part
        .parse::<IpAddr>()
        .map_err(|_| invalid_prefix_error())?;
    let max_len: u8 = match address {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    let prefix_len = match length_part {
        Some(length) => {
            if length.is_empty() || !length.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid_prefix_error());
            }
            let parsed = length.parse::<u16>().map_err(|_| invalid_prefix_error())?;
            if parsed > u16::from(max_len) {
                return Err(invalid_prefix_error());
            }
            parsed as u8
        }
        None => max_len,
    };
    let canonical = match address {
        IpAddr::V4(address) => {
            let bits = u32::from(address);
            let mask = if prefix_len == 0 {
                0
            } else if prefix_len == 32 {
                u32::MAX
            } else {
                u32::MAX << (32 - u32::from(prefix_len))
            };
            Ipv4Addr::from(bits & mask).to_string()
        }
        IpAddr::V6(address) => {
            let bits = u128::from(address);
            let mask = if prefix_len == 0 {
                0
            } else if prefix_len == 128 {
                u128::MAX
            } else {
                u128::MAX << (128 - u32::from(prefix_len))
            };
            Ipv6Addr::from(bits & mask).to_string()
        }
    };
    Ok(Some(format!("{canonical}/{prefix_len}")))
}

pub async fn list_asns(
    State(state): State<AppState>,
    Query(query): Query<NetworkAsnsQuery>,
) -> Result<Json<NetworkRoutingPage<NetworkAsnSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = AsnFilters {
        country: parse_country(query.country)?,
        q: parse_q(query.q)?,
        has_ixp: parse_bool_flag("has_ixp", query.has_ixp)?,
        has_prefix: parse_bool_flag("has_prefix", query.has_prefix)?,
        relationship: parse_relationship(query.relationship)?,
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(NetworkRoutingPage {
        page: network_routing::list_asns(&state.db, &filters, page).await?,
        logical_notice: LOGICAL_NOTICE.to_string(),
    }))
}

pub async fn get_asn(
    State(state): State<AppState>,
    Path(raw_asn): Path<String>,
    Query(query): Query<NetworkAsnDetailQuery>,
) -> Result<Json<NetworkAsnDetail>, ApiError> {
    reject_as_of(query.as_of)?;
    let asn = parse_asn_path(&raw_asn)?;
    network_routing::get_asn_detail(&state.db, asn)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("ASN not found"))
}

pub async fn list_prefixes(
    State(state): State<AppState>,
    Query(query): Query<NetworkPrefixesQuery>,
) -> Result<Json<NetworkRoutingPage<NetworkPrefixSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = PrefixFilters {
        prefix: parse_prefix(query.prefix)?,
        origin_asn: parse_asn_option("origin_asn", query.origin_asn)?,
        country: parse_country(query.country)?,
        rpki_status: parse_rpki_status(query.rpki_status)?,
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(NetworkRoutingPage {
        page: network_routing::list_prefixes(&state.db, &filters, page).await?,
        logical_notice: LOGICAL_NOTICE.to_string(),
    }))
}

pub async fn list_peering(
    State(state): State<AppState>,
    Query(query): Query<NetworkPeeringQuery>,
) -> Result<Json<NetworkRoutingPage<NetworkPeeringEdgeSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = PeeringFilters {
        asn: parse_asn_option("asn", query.asn)?,
        relationship: parse_relationship(query.relationship)?,
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(NetworkRoutingPage {
        page: network_routing::list_peering(&state.db, &filters, page).await?,
        logical_notice: LOGICAL_NOTICE.to_string(),
    }))
}

pub async fn get_routing_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkRoutingAnalyticsQuery>,
) -> Result<Json<NetworkRoutingAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    Ok(Json(
        network_routing::load_routing_analytics(&state.db, country.as_deref()).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_validators_accept_allowlists_and_normalize() {
        assert_eq!(
            parse_bool_flag("has_ixp", Some(" TRUE ".to_string())).expect("valid"),
            Some(true)
        );
        assert_eq!(
            parse_bool_flag("has_ixp", Some("false".to_string())).expect("valid"),
            Some(false)
        );
        assert!(parse_bool_flag("has_ixp", Some("1".to_string())).is_err());
        assert_eq!(
            parse_relationship(Some(" peer ".to_string())).expect("valid"),
            Some("PEER".to_string())
        );
        assert!(parse_relationship(Some("BOGUS".to_string())).is_err());
        assert_eq!(
            parse_rpki_status(Some("invalid".to_string())).expect("valid"),
            Some("INVALID".to_string())
        );
        assert!(parse_rpki_status(Some("BOGUS".to_string())).is_err());
        assert!(parse_asn_option("asn", Some(0)).is_err());
        assert!(parse_asn_option("asn", Some(MAX_ASN)).is_ok());
        assert!(parse_asn_option("asn", Some(MAX_ASN + 1)).is_err());
        assert!(parse_asn_path("abc").is_err());
        assert!(parse_asn_path("0").is_err());
        assert_eq!(parse_asn_path("64500").expect("valid"), 64500);
        assert_eq!(
            parse_q(Some("a".repeat(MAX_Q_CHARS))).expect("valid"),
            Some("a".repeat(MAX_Q_CHARS))
        );
        assert!(parse_q(Some("a".repeat(MAX_Q_CHARS + 1))).is_err());
    }

    #[test]
    fn prefix_validation_canonicalizes_and_rejects_injection() {
        assert_eq!(
            parse_prefix(Some("198.51.100.0/24".to_string())).expect("valid"),
            Some("198.51.100.0/24".to_string())
        );
        assert_eq!(
            parse_prefix(Some("198.51.100.5/24".to_string())).expect("valid"),
            Some("198.51.100.0/24".to_string())
        );
        assert_eq!(
            parse_prefix(Some("2001:db8::/32".to_string())).expect("valid"),
            Some("2001:db8::/32".to_string())
        );
        assert_eq!(
            parse_prefix(Some("192.0.2.10".to_string())).expect("valid"),
            Some("192.0.2.10/32".to_string())
        );
        assert_eq!(
            parse_prefix(Some("::1".to_string())).expect("valid"),
            Some("::1/128".to_string())
        );
        for invalid in [
            "not-a-prefix",
            "198.51.100.0/33",
            "2001:db8::/129",
            "198.51.100.0/24' OR 1=1",
            "198.51.100.0/-1",
            "198.51.100.0/",
        ] {
            assert!(
                parse_prefix(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }
}
