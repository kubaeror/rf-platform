//! Read-only admin API request log list and export endpoints.
//!
//! Mounted under the admin router, so both endpoints require an authenticated
//! admin session. Reads are not audited themselves (only state-changing
//! methods are recorded). Exports contain the same already-redacted log
//! columns as the list endpoint — never request bodies, cookies, or raw
//! secrets.

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{Json, Response};
use axum::routing::get;
use chrono::{DateTime, SecondsFormat, Utc};

use crate::AppState;
use crate::db::request_log::{self, RequestLogFilters};
use crate::error::ApiError;
use crate::export;
use crate::models::{
    Page, RequestLogEntry, RequestLogExportFilters, RequestLogExportQuery,
    RequestLogExportResponse, RequestLogQuery,
};
use crate::routes::{normalize, pagination};

const ALLOWED_METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const MAX_USERNAME_CHARS: usize = 128;
const MAX_ROUTE_CHARS: usize = 120;
const DEFAULT_EXPORT_LIMIT: i64 = 10_000;
const MAX_EXPORT_LIMIT: i64 = 50_000;
const REQUEST_LOG_CSV_HEADER: &str = "\
id,created_at,username,method,route,query,query_keys,status,duration_ms,\
response_bytes,source_ip,user_agent";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/request-log", get(list_request_log))
        .route("/api/v1/admin/request-log/export", get(export_request_log))
}

/// List API request log rows newest first with filters and pagination.
pub async fn list_request_log(
    State(state): State<AppState>,
    Query(query): Query<RequestLogQuery>,
) -> Result<Json<Page<RequestLogEntry>>, ApiError> {
    let filters = parse_filters(
        query.username,
        query.method,
        query.route,
        query.status,
        query.from,
        query.to,
    )?;
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        request_log::list_entries(&state.db, &filters, page.limit, page.offset).await?,
    ))
}

/// Download the filtered request log as a CSV or JSON attachment.
pub async fn export_request_log(
    State(state): State<AppState>,
    Query(query): Query<RequestLogExportQuery>,
) -> Result<Response, ApiError> {
    let format = ExportFormat::parse(query.format)?;
    let limit = parse_export_limit(query.limit)?;
    let filters = parse_filters(
        query.username,
        query.method,
        query.route,
        query.status,
        query.from,
        query.to,
    )?;

    let (items, truncated) = request_log::export_entries(&state.db, &filters, limit).await?;
    let generated_at = Utc::now();
    let filename = format!(
        "rf-request-log-{}.{}",
        generated_at.format("%Y%m%d"),
        format.extension()
    );

    let body = match format {
        ExportFormat::Json => {
            let response = RequestLogExportResponse {
                generated_at,
                filters: RequestLogExportFilters {
                    username: filters.username.clone(),
                    method: filters.method.clone(),
                    route: filters.route.clone(),
                    status: filters.status,
                    from: filters.from,
                    to: filters.to,
                },
                row_count: items.len(),
                limit,
                truncated,
                items,
            };
            serde_json::to_string(&response).map_err(|error| {
                tracing::error!(%error, "request log export JSON rendering failed");
                ApiError::internal("request log export unavailable")
            })?
        }
        ExportFormat::Csv => render_csv(&items),
    };

    export_response(format.content_type(), &filename, body, truncated)
}

fn parse_filters(
    username: Option<String>,
    method: Option<String>,
    route: Option<String>,
    status: Option<String>,
    from: Option<String>,
    to: Option<String>,
) -> Result<RequestLogFilters, ApiError> {
    let username = normalize(username);
    if let Some(value) = &username
        && value.chars().count() > MAX_USERNAME_CHARS
    {
        return Err(ApiError::bad_request(format!(
            "username must be at most {MAX_USERNAME_CHARS} characters"
        )));
    }

    let route = normalize(route);
    if let Some(value) = &route
        && value.chars().count() > MAX_ROUTE_CHARS
    {
        return Err(ApiError::bad_request(format!(
            "route must be at most {MAX_ROUTE_CHARS} characters"
        )));
    }

    let method = match normalize(method) {
        None => None,
        Some(value) if ALLOWED_METHODS.contains(&value.as_str()) => Some(value),
        Some(_) => {
            return Err(ApiError::bad_request(format!(
                "method must be one of {}",
                ALLOWED_METHODS.join(", ")
            )));
        }
    };

    let status = match normalize(status) {
        None => None,
        Some(raw) => match raw.parse::<i16>() {
            Ok(value) if (100..=599).contains(&value) => Some(value),
            _ => {
                return Err(ApiError::bad_request("status must be between 100 and 599"));
            }
        },
    };

    let from = parse_timestamp(from, "from")?;
    let to = parse_timestamp(to, "to")?;
    if let (Some(from), Some(to)) = (from, to)
        && from > to
    {
        return Err(ApiError::bad_request("from must be on or before to"));
    }

    Ok(RequestLogFilters {
        username,
        method,
        route,
        status,
        from,
        to,
    })
}

fn parse_timestamp(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<DateTime<Utc>>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };

    DateTime::parse_from_rfc3339(&raw)
        .map(|timestamp| Some(timestamp.with_timezone(&Utc)))
        .map_err(|_| ApiError::bad_request(format!("{field} must be an RFC3339 timestamp")))
}

fn parse_export_limit(value: Option<String>) -> Result<i64, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(DEFAULT_EXPORT_LIMIT);
    };

    match raw.parse::<i64>() {
        Ok(limit) if (1..=MAX_EXPORT_LIMIT).contains(&limit) => Ok(limit),
        _ => Err(ApiError::bad_request("limit must be between 1 and 50000")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    fn parse(value: Option<String>) -> Result<Self, ApiError> {
        match normalize(value).as_deref() {
            Some("csv") => Ok(Self::Csv),
            Some("json") => Ok(Self::Json),
            _ => Err(ApiError::bad_request("format must be csv or json")),
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Csv => "text/csv; charset=utf-8",
            Self::Json => "application/json",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

fn render_csv(items: &[RequestLogEntry]) -> String {
    let mut output = String::new();
    output.push_str(REQUEST_LOG_CSV_HEADER);
    output.push('\n');

    for item in items {
        let fields = [
            item.id.to_string(),
            item.created_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
            item.username.clone().unwrap_or_default(),
            item.method.clone(),
            item.route.clone(),
            item.query.clone().unwrap_or_default(),
            item.query_keys.join("|"),
            item.status.to_string(),
            item.duration_ms.to_string(),
            item.response_bytes
                .map(|value| value.to_string())
                .unwrap_or_default(),
            item.source_ip.clone().unwrap_or_default(),
            item.user_agent.clone().unwrap_or_default(),
        ];
        let row = fields
            .iter()
            .map(|field| export::csv_field(field))
            .collect::<Vec<_>>()
            .join(",");
        output.push_str(&row);
        output.push('\n');
    }

    output
}

fn export_response(
    content_type: &str,
    filename: &str,
    body: String,
    truncated: bool,
) -> Result<Response, ApiError> {
    let disposition = export::content_disposition(filename);
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .map_err(|_| ApiError::internal("request log export unavailable"))?,
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)
            .map_err(|_| ApiError::internal("request log export unavailable"))?,
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-export-truncated"),
        HeaderValue::from_static(if truncated { "true" } else { "false" }),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_entry() -> RequestLogEntry {
        RequestLogEntry {
            id: 7,
            created_at: DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
                .expect("timestamp")
                .with_timezone(&Utc),
            user_id: Some(Uuid::nil()),
            username: Some("anna".to_string()),
            method: "GET".to_string(),
            route: "/api/v1/search,\"quoted\"".to_string(),
            query: Some("q=Warszawa, \"Centrum\"\nnext".to_string()),
            query_keys: vec!["q".to_string(), "token".to_string()],
            status: 200,
            duration_ms: 17,
            response_bytes: Some(1234),
            source_ip: Some("203.0.113.5".to_string()),
            user_agent: Some("agent (comma, \"quote\")".to_string()),
        }
    }

    #[test]
    fn filters_normalize_blank_trim_and_validate() {
        let filters = parse_filters(
            Some("  anna  ".to_string()),
            Some(" GET ".to_string()),
            Some("  /bts  ".to_string()),
            Some(" 404 ".to_string()),
            Some(" 2026-01-02T01:00:00+01:00 ".to_string()),
            Some(" 2026-01-02T00:00:00Z ".to_string()),
        )
        .expect("valid filters");
        assert_eq!(filters.username.as_deref(), Some("anna"));
        assert_eq!(filters.method.as_deref(), Some("GET"));
        assert_eq!(filters.route.as_deref(), Some("/bts"));
        assert_eq!(filters.status, Some(404));
        assert_eq!(
            filters.from,
            Some(
                DateTime::parse_from_rfc3339("2026-01-02T00:00:00Z")
                    .expect("reference")
                    .with_timezone(&Utc)
            )
        );
        assert_eq!(filters.to, filters.from);

        let blank = parse_filters(
            Some("  ".to_string()),
            Some(String::new()),
            Some(" ".to_string()),
            Some(String::new()),
            Some(String::new()),
            Some(String::new()),
        )
        .expect("blank filters are absent");
        assert_eq!(blank.username, None);
        assert_eq!(blank.method, None);
        assert_eq!(blank.route, None);
        assert_eq!(blank.status, None);
        assert_eq!(blank.from, None);
        assert_eq!(blank.to, None);
    }

    #[test]
    fn filters_reject_invalid_values() {
        assert!(parse_filters(None, Some("get".to_string()), None, None, None, None).is_err());
        assert!(parse_filters(None, Some("TRACE".to_string()), None, None, None, None).is_err());
        assert!(parse_filters(None, None, None, Some("99".to_string()), None, None).is_err());
        assert!(parse_filters(None, None, None, Some("600".to_string()), None, None).is_err());
        assert!(parse_filters(None, None, None, Some("abc".to_string()), None, None).is_err());
        assert!(parse_filters(None, None, None, None, Some("bad".to_string()), None).is_err());
        assert!(
            parse_filters(
                None,
                None,
                None,
                None,
                Some("2026-01-03T00:00:00Z".to_string()),
                Some("2026-01-02T00:00:00Z".to_string()),
            )
            .is_err()
        );
        assert!(
            parse_filters(
                Some("a".repeat(MAX_USERNAME_CHARS + 1)),
                None,
                None,
                None,
                None,
                None,
            )
            .is_err()
        );
        assert!(
            parse_filters(
                None,
                None,
                Some("r".repeat(MAX_ROUTE_CHARS + 1)),
                None,
                None,
                None,
            )
            .is_err()
        );
        assert!(
            parse_filters(
                Some("a".repeat(MAX_USERNAME_CHARS)),
                None,
                Some("r".repeat(MAX_ROUTE_CHARS)),
                Some("100".to_string()),
                None,
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn export_format_and_limit_validation() {
        assert_eq!(
            ExportFormat::parse(Some("csv".to_string())).expect("csv"),
            ExportFormat::Csv
        );
        assert_eq!(
            ExportFormat::parse(Some(" json ".to_string())).expect("json"),
            ExportFormat::Json
        );
        for invalid in [
            None,
            Some(String::new()),
            Some("xml".to_string()),
            Some("JSON".to_string()),
        ] {
            assert!(ExportFormat::parse(invalid).is_err());
        }

        assert_eq!(
            parse_export_limit(None).expect("default"),
            DEFAULT_EXPORT_LIMIT
        );
        assert_eq!(
            parse_export_limit(Some(String::new())).expect("blank default"),
            DEFAULT_EXPORT_LIMIT
        );
        assert_eq!(parse_export_limit(Some("1".to_string())).expect("min"), 1);
        assert_eq!(
            parse_export_limit(Some("50000".to_string())).expect("max"),
            MAX_EXPORT_LIMIT
        );
        for invalid in ["0", "-1", "50001", "abc"] {
            assert!(
                parse_export_limit(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn csv_rendering_escapes_fields_and_joins_query_keys() {
        let body = render_csv(&[sample_entry()]);
        let mut lines = body.lines();
        assert_eq!(lines.next(), Some(REQUEST_LOG_CSV_HEADER));
        let row = lines.collect::<Vec<_>>().join("\n");
        assert_eq!(
            row,
            "7,2026-01-02T03:04:05Z,anna,GET,\"/api/v1/search,\"\"quoted\"\"\",\"q=Warszawa, \"\"Centrum\"\"\nnext\",q|token,200,17,1234,203.0.113.5,\"agent (comma, \"\"quote\"\")\""
        );
        assert!(body.ends_with('\n'));
    }

    #[test]
    fn csv_rendering_renders_null_fields_as_empty() {
        let mut entry = sample_entry();
        entry.username = None;
        entry.query = None;
        entry.query_keys = Vec::new();
        entry.response_bytes = None;
        entry.source_ip = None;
        entry.user_agent = None;
        let body = render_csv(&[entry]);
        let expected = [
            "7",
            "2026-01-02T03:04:05Z",
            "",
            "GET",
            "\"/api/v1/search,\"\"quoted\"\"\"",
            "",
            "",
            "200",
            "17",
            "",
            "",
            "",
        ]
        .join(",");
        assert!(body.ends_with(&format!("{expected}\n")), "{body}");
    }
}
