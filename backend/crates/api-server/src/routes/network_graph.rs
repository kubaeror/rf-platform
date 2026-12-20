//! Wave 7 current-only, source-gated multi-hop network path and resilience
//! simulation JSON endpoints.
//!
//! `GET /api/infra/v1/network/graph/paths` and
//! `GET /api/infra/v1/network/graph/resilience` are mounted in the protected
//! router (`require_auth`, GET without CSRF, global `Cache-Control: no-store`),
//! reject `as_of` with the shared current-data message, validate every query
//! parameter (including repeatable or CSV avoid filters) before touching the
//! database, and delegate all source gating/graph logic to
//! `db::network_graph`.

use std::collections::{BTreeSet, HashMap};

use axum::Json;
use axum::Router;
use axum::extract::{RawQuery, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_graph::{self, PathSearchRequest, ResilienceFailure};
use crate::error::ApiError;
use crate::models::{NetworkPathSearchResponse, NetworkResilienceResponse};

use super::network_routes::reject_as_of;

const MAX_AVOID_ENTRIES: usize = 20;
const DEFAULT_MAX_HOPS: u32 = 4;
const MIN_MAX_HOPS: u32 = 1;
const MAX_MAX_HOPS: u32 = 6;
const DEFAULT_LIMIT: u32 = 10;
const MIN_LIMIT: u32 = 1;
const MAX_LIMIT: u32 = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/graph/paths", get(get_paths))
        .route(
            "/api/infra/v1/network/graph/resilience",
            get(get_resilience),
        )
}

struct ParsedQuery {
    values: HashMap<String, Vec<String>>,
}

impl ParsedQuery {
    fn parse(raw: Option<&str>) -> Self {
        let mut values: HashMap<String, Vec<String>> = HashMap::new();
        if let Some(raw) = raw {
            for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
                values
                    .entry(key.into_owned())
                    .or_default()
                    .push(value.into_owned());
            }
        }
        Self { values }
    }

    fn has(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    fn single(&self, key: &str) -> Result<Option<String>, ApiError> {
        match self.values.get(key) {
            None => Ok(None),
            Some(values) if values.len() == 1 => Ok(Some(values[0].trim().to_string())),
            Some(_) => Err(ApiError::bad_request(format!("{key} must not be repeated"))),
        }
    }

    fn tokens(&self, key: &str) -> Result<Vec<String>, ApiError> {
        let mut tokens = Vec::new();
        for value in self.values.get(key).into_iter().flatten() {
            for raw in value.split(',') {
                let token = raw.trim();
                if token.is_empty() {
                    return Err(ApiError::bad_request(format!(
                        "{key} must not contain empty entries"
                    )));
                }
                tokens.push(token.to_string());
            }
        }
        Ok(tokens)
    }
}

fn reject_current_as_of(query: &ParsedQuery) -> Result<(), ApiError> {
    if query.has("as_of") {
        return reject_as_of(Some(String::new()));
    }
    Ok(())
}

fn parse_required_positive_id(query: &ParsedQuery, field: &str) -> Result<i64, ApiError> {
    let Some(raw) = query.single(field)? else {
        return Err(ApiError::bad_request(format!("{field} is required")));
    };
    if raw.is_empty() {
        return Err(ApiError::bad_request(format!(
            "{field} must be a positive integer"
        )));
    }
    let value = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request(format!("{field} must be a positive integer")))?;
    if value <= 0 {
        return Err(ApiError::bad_request(format!("{field} must be positive")));
    }
    Ok(value)
}

fn parse_bounded_u32(
    query: &ParsedQuery,
    field: &str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, ApiError> {
    let Some(raw) = query.single(field)? else {
        return Ok(default);
    };
    let value = raw
        .parse::<u32>()
        .map_err(|_| ApiError::bad_request(format!("{field} must be a non-negative integer")))?;
    if !(min..=max).contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{field} must be between {min} and {max}"
        )));
    }
    Ok(value)
}

fn parse_offset(query: &ParsedQuery) -> Result<u32, ApiError> {
    let Some(raw) = query.single("offset")? else {
        return Ok(0);
    };
    raw.parse::<u32>()
        .map_err(|_| ApiError::bad_request("offset must be a non-negative integer"))
}

fn parse_avoid_countries(query: &ParsedQuery) -> Result<BTreeSet<String>, ApiError> {
    let tokens = query.tokens("avoid_country")?;
    if tokens.len() > MAX_AVOID_ENTRIES {
        return Err(ApiError::bad_request(format!(
            "avoid_country must have at most {MAX_AVOID_ENTRIES} entries"
        )));
    }
    let mut countries = BTreeSet::new();
    for token in tokens {
        let country = token.to_ascii_uppercase();
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(ApiError::bad_request(
                "avoid_country must be a two-letter country code",
            ));
        }
        countries.insert(country);
    }
    Ok(countries)
}

fn parse_avoid_ids(query: &ParsedQuery, field: &str) -> Result<BTreeSet<i64>, ApiError> {
    let tokens = query.tokens(field)?;
    if tokens.len() > MAX_AVOID_ENTRIES {
        return Err(ApiError::bad_request(format!(
            "{field} must have at most {MAX_AVOID_ENTRIES} entries"
        )));
    }
    let mut ids = BTreeSet::new();
    for token in tokens {
        let value = token.parse::<i64>().map_err(|_| {
            ApiError::bad_request(format!("{field} must contain positive integers"))
        })?;
        if value <= 0 {
            return Err(ApiError::bad_request(format!(
                "{field} must contain positive integers"
            )));
        }
        ids.insert(value);
    }
    Ok(ids)
}

fn parse_path_request(query: &ParsedQuery) -> Result<PathSearchRequest, ApiError> {
    let from_city_id = parse_required_positive_id(query, "from_city_id")?;
    let to_city_id = parse_required_positive_id(query, "to_city_id")?;
    if from_city_id == to_city_id {
        return Err(ApiError::bad_request(
            "from_city_id and to_city_id must be different",
        ));
    }
    let max_hops = parse_bounded_u32(
        query,
        "max_hops",
        DEFAULT_MAX_HOPS,
        MIN_MAX_HOPS,
        MAX_MAX_HOPS,
    )?;
    let limit = parse_bounded_u32(query, "limit", DEFAULT_LIMIT, MIN_LIMIT, MAX_LIMIT)?;
    let offset = parse_offset(query)?;
    Ok(PathSearchRequest {
        from_city_id,
        to_city_id,
        max_hops: i64::from(max_hops),
        avoid_countries: parse_avoid_countries(query)?,
        avoid_route_ids: parse_avoid_ids(query, "avoid_route_id")?,
        avoid_landing_ids: parse_avoid_ids(query, "avoid_landing_id")?,
        limit: limit as usize,
        offset: offset as usize,
    })
}

fn parse_resilience_failure(query: &ParsedQuery) -> Result<ResilienceFailure, ApiError> {
    let keys = [
        "fail_city_id",
        "fail_landing_id",
        "fail_route_id",
        "fail_country",
    ];
    let present: Vec<&str> = keys.iter().copied().filter(|key| query.has(key)).collect();
    if present.len() != 1 {
        return Err(ApiError::bad_request(
            "exactly one of fail_city_id, fail_landing_id, fail_route_id, fail_country is required",
        ));
    }
    match present[0] {
        "fail_city_id" => Ok(ResilienceFailure::City(parse_required_positive_id(
            query,
            "fail_city_id",
        )?)),
        "fail_landing_id" => Ok(ResilienceFailure::Landing(parse_required_positive_id(
            query,
            "fail_landing_id",
        )?)),
        "fail_route_id" => Ok(ResilienceFailure::Route(parse_required_positive_id(
            query,
            "fail_route_id",
        )?)),
        "fail_country" => {
            let raw = query.single("fail_country")?.unwrap_or_default();
            let country = raw.to_ascii_uppercase();
            if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                return Err(ApiError::bad_request(
                    "fail_country must be a two-letter country code",
                ));
            }
            Ok(ResilienceFailure::Country(country))
        }
        _ => unreachable!("present keys are limited to the four failure fields"),
    }
}

pub async fn get_paths(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<NetworkPathSearchResponse>, ApiError> {
    let query = ParsedQuery::parse(raw.as_deref());
    reject_current_as_of(&query)?;
    let request = parse_path_request(&query)?;
    Ok(Json(
        network_graph::search_paths(&state.db, &request).await?,
    ))
}

pub async fn get_resilience(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<NetworkResilienceResponse>, ApiError> {
    let query = ParsedQuery::parse(raw.as_deref());
    reject_current_as_of(&query)?;
    let failure = parse_resilience_failure(&query)?;
    Ok(Json(
        network_graph::simulate_resilience(&state.db, &failure).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        ParsedQuery, parse_avoid_countries, parse_avoid_ids, parse_path_request,
        parse_resilience_failure,
    };
    use crate::db::network_graph::ResilienceFailure;

    #[test]
    fn path_query_parses_defaults_csv_and_repeated_avoid_filters() {
        let query = ParsedQuery::parse(Some(
            "from_city_id=1&to_city_id=4&avoid_country=pl,de&avoid_country=fr\
             &avoid_route_id=2,3&avoid_route_id=4&avoid_landing_id=5&avoid_landing_id=6,7\
             &limit=3&offset=2",
        ));
        let request = parse_path_request(&query).expect("valid request");
        assert_eq!(request.from_city_id, 1);
        assert_eq!(request.to_city_id, 4);
        assert_eq!(request.max_hops, 4);
        assert_eq!(request.limit, 3);
        assert_eq!(request.offset, 2);
        assert_eq!(
            request.avoid_countries.into_iter().collect::<Vec<_>>(),
            vec!["DE".to_string(), "FR".to_string(), "PL".to_string()]
        );
        assert_eq!(
            request.avoid_route_ids.into_iter().collect::<Vec<_>>(),
            vec![2, 3, 4]
        );
        assert_eq!(
            request.avoid_landing_ids.into_iter().collect::<Vec<_>>(),
            vec![5, 6, 7]
        );
    }

    #[test]
    fn path_query_rejects_invalid_ranges_and_duplicate_singletons() {
        for raw in [
            "",
            "to_city_id=2",
            "from_city_id=1",
            "from_city_id=0&to_city_id=2",
            "from_city_id=1&to_city_id=1",
            "from_city_id=1&to_city_id=2&max_hops=0",
            "from_city_id=1&to_city_id=2&max_hops=7",
            "from_city_id=1&to_city_id=2&limit=0",
            "from_city_id=1&to_city_id=2&limit=11",
            "from_city_id=1&to_city_id=2&offset=-1",
            "from_city_id=1&to_city_id=2&from_city_id=3",
            "from_city_id=1&to_city_id=2&avoid_country=POL",
            "from_city_id=1&to_city_id=2&avoid_country=",
            "from_city_id=1&to_city_id=2&avoid_country=PL,",
            "from_city_id=1&to_city_id=2&avoid_country=PL,,DE",
            "from_city_id=1&to_city_id=2&avoid_route_id=",
            "from_city_id=1&to_city_id=2&avoid_route_id=1,,2",
            "from_city_id=1&to_city_id=2&avoid_landing_id=",
            "from_city_id=1&to_city_id=2&avoid_route_id=0",
            "from_city_id=1&to_city_id=2&avoid_landing_id=x",
        ] {
            let query = ParsedQuery::parse(Some(raw));
            assert!(parse_path_request(&query).is_err(), "{raw}");
        }
        assert_eq!(
            parse_avoid_countries(&ParsedQuery::parse(Some(&"avoid_country=PL&".repeat(21))))
                .expect_err("too many")
                .to_string(),
            "avoid_country must have at most 20 entries"
        );
        assert!(
            parse_avoid_ids(
                &ParsedQuery::parse(Some(&"avoid_route_id=1&".repeat(21))),
                "avoid_route_id"
            )
            .is_err()
        );
    }

    #[test]
    fn resilience_query_requires_exactly_one_valid_failure() {
        let query = ParsedQuery::parse(Some("fail_city_id=7"));
        assert!(matches!(
            parse_resilience_failure(&query),
            Ok(ResilienceFailure::City(7))
        ));
        let query = ParsedQuery::parse(Some("fail_landing_id=8"));
        assert!(matches!(
            parse_resilience_failure(&query),
            Ok(ResilienceFailure::Landing(8))
        ));
        let query = ParsedQuery::parse(Some("fail_route_id=9"));
        assert!(matches!(
            parse_resilience_failure(&query),
            Ok(ResilienceFailure::Route(9))
        ));
        let query = ParsedQuery::parse(Some("fail_country=pl"));
        assert!(matches!(
            parse_resilience_failure(&query),
            Ok(ResilienceFailure::Country(country)) if country == "PL"
        ));

        for raw in [
            "",
            "fail_city_id=1&fail_route_id=2",
            "fail_city_id=0",
            "fail_city_id=1&fail_city_id=2",
            "fail_landing_id=x",
            "fail_route_id=-1",
            "fail_country=",
            "fail_country=POL",
        ] {
            let query = ParsedQuery::parse(Some(raw));
            assert!(parse_resilience_failure(&query).is_err(), "{raw}");
        }
    }
}
