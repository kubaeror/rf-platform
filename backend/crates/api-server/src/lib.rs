pub mod admin;
pub mod audit;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod events;
pub mod export;
pub mod export_datasets;
pub mod feature_flags;
pub mod manual_store;
pub mod metrics;
pub mod models;
pub mod request_log;
pub mod routes;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::middleware::{self, Next};
use axum::response::{Json, Response};
use axum::routing::{any, get};
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::trace::{MakeSpan, TraceLayer};

pub use auth::{
    CSRF_COOKIE, SESSION_COOKIE, clear_cookie, cookie_value, csrf_cookie, hash_password,
    hash_token, new_csrf_token, new_token, require_admin, require_auth, require_csrf,
    session_cookie, validate_csrf, verify_password,
};
pub use config::ApiConfig;
pub use error::ApiError;
pub use models::{CurrentUser, Role};

/// Highest migration version this binary was built against.
///
/// `/ready` refuses to report ready while the database is behind it, so an API
/// is never sent traffic against an older schema. Update this constant in the
/// same change that adds a migration under `backend/migrations`.
pub const EXPECTED_SCHEMA_VERSION: i64 = 63;

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    /// Single-connection pool reserved for `/ready` so request bursts cannot
    /// starve readiness checks (or trigger a deploy rollback) by exhausting
    /// the main request pool.
    pub ready_db: sqlx::PgPool,
    pub redis: deadpool_redis::Pool,
    pub config: Arc<ApiConfig>,
    pub manual_store: manual_store::ManualImportStore,
    pub events: events::EventHub,
    pub request_log: request_log::RequestLogHandle,
    pub metrics: Option<metrics::MetricsState>,
    /// Per-instance feature flag cache (5 s TTL, locally invalidated on PATCH).
    pub flags: feature_flags::FlagStore,
}

impl AppState {
    pub fn for_test() -> Self {
        Self::from_config(Arc::new(ApiConfig::for_test()))
    }

    pub fn for_test_unreachable() -> Self {
        let mut config = ApiConfig::for_test();
        config.database_url = "postgres://rf:rf_dev_password@127.0.0.1:1/rf_platform".to_string();
        config.redis_url = "redis://127.0.0.1:1".to_string();
        Self::from_config(Arc::new(config))
    }

    /// Test state with an isolated `#[sqlx::test]` database.
    ///
    /// The Redis pool honors `REDIS_URL` and falls back to the local default
    /// (`redis://127.0.0.1:6379`) when it is unset or blank.
    pub fn for_test_with_db(db: sqlx::PgPool) -> Self {
        let redis_url = std::env::var("REDIS_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| ApiConfig::for_test().redis_url);

        let mut state = Self::from_config(Arc::new(ApiConfig::for_test_with_redis(redis_url)));
        state.db = db.clone();
        state.ready_db = db;
        state
    }

    fn from_config(config: Arc<ApiConfig>) -> Self {
        let metrics = if config.metrics_active() {
            match metrics::install_recorder() {
                Ok(handle) => Some(metrics::MetricsState::new(handle)),
                Err(error) => {
                    tracing::error!(%error, "failed to initialize Prometheus metrics");
                    None
                }
            }
        } else {
            None
        };
        Self {
            db: sqlx::postgres::PgPoolOptions::new()
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy(&config.database_url)
                .expect("lazy postgres pool"),
            ready_db: sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy(&config.database_url)
                .expect("lazy readiness postgres pool"),
            redis: deadpool_redis::Config::from_url(&config.redis_url)
                .create_pool(Some(deadpool_redis::Runtime::Tokio1))
                .expect("redis pool"),
            config,
            manual_store: manual_store::ManualImportStore::in_memory(),
            events: events::EventHub::default(),
            // Test constructors are no-op by default: existing tests must not
            // need a writer task or database writes. DB/request-log tests
            // replace this handle with an enabled channel explicitly.
            request_log: request_log::RequestLogHandle::disabled(),
            metrics,
            flags: feature_flags::FlagStore::new(),
        }
    }
}

pub fn app(state: AppState) -> Router {
    let request_log_state = state.clone();
    let metrics_state = state.clone();
    let admin = routes::admin::router()
        .merge(routes::admin_alerts::router())
        .merge(routes::live_admin::router())
        .merge(routes::sources::router())
        .merge(routes::manual_imports::router())
        .merge(routes::bts_admin::router())
        .merge(routes::bts_quality::router())
        .merge(routes::admin_audit::router())
        .merge(routes::request_log::router())
        .merge(routes::slo::router())
        .merge(routes::flags::admin_router())
        .merge(routes::network_admin::router())
        // Admin middleware order (bottom to top): require_admin runs inside the
        // audit middleware so its 403 denials are recorded with the actor,
        // while require_csrf/require_auth wrap the whole protected router.
        .route_layer(middleware::from_fn_with_state(state.clone(), require_admin))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            audit::audit_admin_middleware,
        ));

    let protected = Router::new()
        .merge(routes::auth::protected_router())
        .merge(routes::map::router())
        .merge(routes::live::router())
        .merge(routes::aprs::router())
        .merge(routes::mesh::router())
        .merge(routes::stations::router())
        .merge(routes::scan::router())
        .merge(routes::los::router())
        .merge(routes::chirp::router())
        .merge(routes::exports::router())
        .merge(routes::external::router())
        .merge(routes::aviation::router())
        .merge(routes::broadcast::router())
        .merge(routes::bts::router())
        .merge(routes::bts_analytics::router())
        .merge(routes::changes::router())
        .merge(routes::cell_sites::router())
        .merge(routes::amateur::router())
        .merge(routes::maritime::router())
        .merge(routes::infra::router())
        .merge(routes::lorawan::router())
        .merge(routes::satellites::router())
        .merge(routes::propagation::router())
        .merge(routes::watchdogs::router())
        .merge(routes::events::router())
        .merge(routes::watchdog_feed::management_router())
        .merge(routes::push::router())
        .merge(routes::environment::router())
        .merge(routes::analytics::router())
        .merge(routes::nearby::router())
        .merge(routes::network::router())
        .merge(routes::network_analytics::router())
        .merge(routes::network_backbone_analytics::router())
        .merge(routes::network_bandwidth::router())
        .merge(routes::network_coverage::router())
        .merge(routes::network_facility_context::router())
        .merge(routes::network_graph::router())
        .merge(routes::network_outages::router())
        .merge(routes::network_history::router())
        .merge(routes::network_routes::router())
        .merge(routes::network_routing::router())
        .merge(routes::search::router())
        .merge(routes::data_sources::router())
        .merge(routes::me::router())
        .merge(routes::notifications::router())
        .merge(routes::preferences::router())
        .merge(admin)
        // Middleware order (innermost after auth/CSRF): maintenance/read-only
        // mode checks run after require_auth and require_csrf so unauthenticated
        // requests remain 401 and missing CSRF remains 403 before a 503 mode
        // response. Admins bypass both modes inside the middleware.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            feature_flags::feature_flag_middleware,
        ))
        .route_layer(middleware::from_fn(require_csrf))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        // Bearer-token gated operations endpoint; mounted outside protected
        // auth/CSRF and returns 404 unless enabled with a token configured.
        // `any` lets the handler strictly reject non-GET methods (including
        // HEAD) with 405 instead of axum's implicit GET-for-HEAD fallback.
        .route("/metrics", any(metrics::metrics_handler))
        .merge(routes::flags::public_router())
        .merge(routes::auth::public_router())
        .merge(routes::watchdog_feed::public_router())
        .merge(protected)
        .with_state(state)
        .layer(TraceLayer::new_for_http().make_span_with(RedactingMakeSpan))
        // SSE must stream unbuffered: never compress text/event-stream even
        // when a client offers gzip/br. DefaultPredicate already excludes SSE;
        // combining with NotForContentType::SSE makes the requirement explicit.
        .layer(
            CompressionLayer::new()
                .compress_when(DefaultPredicate::new().and(NotForContentType::SSE)),
        )
        .layer(middleware::from_fn(no_store_json))
        // Observes every route (health, public login/feed, protected handlers,
        // 401/403 responses) and inserts RequestLogContext before auth layers.
        // Never reads bodies or changes responses.
        .layer(middleware::from_fn_with_state(
            request_log_state,
            request_log::request_log_middleware,
        ))
        // Outermost layer: Prometheus HTTP counter/histogram for every
        // response except `/metrics` itself. Cheap no-op when disabled and
        // never changes response headers/status/body.
        .layer(middleware::from_fn_with_state(
            metrics_state,
            metrics::metrics_middleware,
        ))
}

/// Request tracing span mirroring tower-http's default DEBUG fields, but with
/// the public Atom feed bearer token redacted from the logged URI.
#[derive(Clone, Debug, Default)]
struct RedactingMakeSpan;

impl<B> MakeSpan<B> for RedactingMakeSpan {
    fn make_span(&mut self, request: &axum::http::Request<B>) -> tracing::Span {
        let uri = redact_trace_uri(request.uri());
        tracing::debug_span!(
            "request",
            method = %request.method(),
            uri = %uri,
            version = ?request.version(),
        )
    }
}

/// Redact a request URI for tracing without assuming origin-form.
///
/// `http::Uri` can represent absolute-form targets (`GET http://host/path
/// HTTP/1.1`) and non-canonical paths; `uri.to_string()` leaves the scheme and
/// authority in front of the feed prefix, bypassing the path-only redactor.
/// Log only the path with the token masked plus the same sanitized query form
/// used by the request log (sensitive values redacted, bounded length).
fn redact_trace_uri(uri: &axum::http::Uri) -> String {
    let path = redact_trace_path(uri.path());
    match request_log::normalize_query(uri.query()) {
        (Some(query), _) => format!("{path}?{query}"),
        (None, _) => path,
    }
}

/// Mask a feed token even if the feed prefix appears after non-canonical
/// path prefixes (for example duplicate slashes or dot segments).
fn redact_trace_path(path: &str) -> String {
    let prefix = routes::watchdog_feed::FEED_PATH_PREFIX;
    if let Some(index) = path.find(prefix) {
        let (before, feed_path) = path.split_at(index);
        return format!(
            "{before}{}",
            routes::watchdog_feed::redact_feed_token_uri(feed_path)
        );
    }
    routes::watchdog_feed::redact_feed_token_uri(path)
}

/// Marks JSON responses as non-cacheable while leaving MVT tiles untouched.
async fn no_store_json(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));

    if is_json {
        response
            .headers_mut()
            .entry(CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }

    response
}

async fn health() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn ready(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let check = async {
        sqlx::query("SELECT 1").execute(&state.ready_db).await?;

        // Readiness includes the schema version: traffic must never reach an
        // API whose binary expects migrations the database has not applied.
        // Log the query error separately (never the DSN) so an operator can
        // distinguish a migration-table problem from an unreachable database.
        let version: Option<i64> =
            sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
                .fetch_one(&state.ready_db)
                .await
                .map_err(|error| {
                    tracing::error!(%error, "database schema version query failed");
                    error
                })?;
        if !matches!(version, Some(version) if version >= EXPECTED_SCHEMA_VERSION) {
            tracing::error!(
                expected = EXPECTED_SCHEMA_VERSION,
                found = ?version,
                "database schema is older than the API expects"
            );
            anyhow::bail!("database schema is below the expected version");
        }

        let mut conn = state.redis.get().await.map_err(|e| anyhow::anyhow!(e))?;
        deadpool_redis::redis::cmd("PING")
            .query_async::<String>(&mut conn)
            .await?;
        Ok::<(), anyhow::Error>(())
    };

    match tokio::time::timeout(Duration::from_secs(4), check).await {
        Ok(Ok(())) => Ok(Json(json!({"status": "ready", "db": "ok", "redis": "ok"}))),
        _ => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "not_ready"})),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::redact_trace_uri;
    use axum::http::Uri;

    #[test]
    fn tracing_uri_redaction_handles_absolute_and_non_canonical_targets() {
        let cases = [
            (
                "http://example.test/api/v1/feeds/watchdogs/rfwf_ABSOLUTE_SECRET.atom?limit=5",
                "/api/v1/feeds/watchdogs/<redacted>.atom?limit=5",
            ),
            (
                "http://user:pass@example.test/api/v1/feeds/watchdogs/rfwf%2Esecret%2Eatom?token=QUERYSECRET",
                "/api/v1/feeds/watchdogs/<redacted>.atom?token=[redacted]",
            ),
            (
                "http://example.test//api/v1/feeds/watchdogs/rfwf_DOUBLE_SLASH.atom",
                "//api/v1/feeds/watchdogs/<redacted>.atom",
            ),
            (
                "http://example.test/api/v1/feeds/watchdogs/../watchdogs/rfwf_DOT_SEGMENT.atom",
                "/api/v1/feeds/watchdogs/<redacted>.atom",
            ),
            (
                "/api/v1/feeds/watchdogs/rfwf_secret.a%74om?limit=5",
                "/api/v1/feeds/watchdogs/<redacted>.atom?limit=5",
            ),
            ("/health?limit=5", "/health?limit=5"),
        ];

        for (raw, expected) in cases {
            let uri: Uri = raw.parse().expect("valid request URI");
            let redacted = redact_trace_uri(&uri);
            assert_eq!(redacted, expected, "{raw}");
            for forbidden in ["rfwf_", "ABSOLUTE_SECRET", "QUERYSECRET"] {
                assert!(
                    !redacted.contains(forbidden),
                    "{raw} leaked {forbidden}: {redacted}"
                );
            }
        }
    }
}
