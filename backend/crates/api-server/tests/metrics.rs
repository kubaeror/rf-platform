//! Prometheus `/metrics` endpoint, HTTP middleware, cardinality bounds, and
//! database gauge tests.
//!
//! The DB-backed gauge test needs a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test metrics -- --ignored`

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use api_server::request_log::{ApiRequestLogEntry, RequestLogHandle};
use api_server::{
    ApiConfig, AppState, Role, app,
    metrics::{
        self, BACKUP_LAST_SUCCESS_METRIC, GAUGE_CACHE_TTL, GAUGE_REFRESH_INTERVAL,
        HTTP_DURATION_BUCKETS, METRICS_CONTENT_TYPE, MetricsState, constant_time_eq,
        record_backup_last_success,
    },
};
use axum::Router;
use axum::body::Body;
use axum::http::header::{ALLOW, AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, Method, Request, StatusCode};
use axum::middleware;
use axum::routing::{get, post};
use chrono::{TimeZone, Utc};
use sqlx::PgPool;
use tower::ServiceExt;

const TOKEN: &str = "metrics-test-bearer-token-value";

/// The Prometheus recorder is process-global and `PrometheusHandle::render()`
/// snapshots every series in it. Serialize tests in this binary so exact
/// counter/gauge assertions cannot observe another test's requests, route
/// labels, or dropped-gauge updates. Other test binaries run in separate
/// processes and cannot share this recorder.
static METRICS_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn serial_metrics_test() -> tokio::sync::MutexGuard<'static, ()> {
    METRICS_TEST_LOCK.lock().await
}

#[derive(Debug, Clone)]
struct Sample {
    name: String,
    labels: BTreeMap<String, String>,
    value: f64,
}

fn parse_labels(raw: &str) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        while index < chars.len() && matches!(chars[index], ',' | ' ') {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }
        let key_start = index;
        while index < chars.len() && chars[index] != '=' {
            index += 1;
        }
        let key: String = chars[key_start..index].iter().collect();
        index += 1; // '='
        assert_eq!(
            chars.get(index),
            Some(&'"'),
            "label {key} must start with quote"
        );
        index += 1;
        let mut value = String::new();
        while index < chars.len() {
            match chars[index] {
                '"' => {
                    index += 1;
                    break;
                }
                '\\' => {
                    index += 1;
                    if let Some(next) = chars.get(index) {
                        value.push(*next);
                        index += 1;
                    }
                }
                other => {
                    value.push(other);
                    index += 1;
                }
            }
        }
        labels.insert(key, value);
    }
    labels
}

fn parse_samples(body: &str) -> Vec<Sample> {
    let mut samples = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (series, value) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("metric line has no value: {line}"));
        let value = value
            .parse::<f64>()
            .unwrap_or_else(|_| panic!("metric value is not numeric: {line}"));
        let (name, labels) = match series.split_once('{') {
            Some((name, rest)) => {
                let labels_raw = rest
                    .strip_suffix('}')
                    .unwrap_or_else(|| panic!("malformed labels: {line}"));
                (name.to_string(), parse_labels(labels_raw))
            }
            None => (series.to_string(), BTreeMap::new()),
        };
        samples.push(Sample {
            name,
            labels,
            value,
        });
    }
    samples
}

fn find_sample<'a>(
    samples: &'a [Sample],
    name: &str,
    labels: &[(&str, &str)],
) -> Option<&'a Sample> {
    samples.iter().find(|sample| {
        sample.name == name
            && sample.labels.len() == labels.len()
            && labels
                .iter()
                .all(|(key, value)| sample.labels.get(*key).map(String::as_str) == Some(*value))
    })
}

fn sample_value(body: &str, name: &str, labels: &[(&str, &str)]) -> Option<f64> {
    let samples = parse_samples(body);
    find_sample(&samples, name, labels).map(|sample| sample.value)
}

fn metrics_config(enabled: bool, token: Option<&str>) -> ApiConfig {
    let mut config = ApiConfig::for_test();
    config.metrics_enabled = enabled;
    config.metrics_bearer_token = token.map(str::to_string);
    config
}

fn state_with_config(config: ApiConfig) -> AppState {
    let handle = metrics::install_recorder().expect("install metrics test recorder");
    let mut state = AppState::for_test();
    state.config = Arc::new(config);
    // Pure HTTP tests never touch the database gauges.
    state.metrics = Some(MetricsState::new(handle).without_gauge_refresh());
    state
}

fn state_with_route_limit(config: ApiConfig, limit: usize) -> AppState {
    let handle = metrics::install_recorder().expect("install metrics test recorder");
    let mut state = AppState::for_test();
    state.config = Arc::new(config);
    state.metrics = Some(MetricsState::with_route_limit(handle, limit).without_gauge_refresh());
    state
}

fn state_with_db(pool: PgPool, config: ApiConfig) -> AppState {
    let handle = metrics::install_recorder().expect("install metrics test recorder");
    let mut state = common::state(pool);
    state.config = Arc::new(config);
    state.metrics = Some(MetricsState::new(handle));
    state
}

fn request(method: Method, uri: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("build request")
}

fn request_with_bearer(method: Method, uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("build request")
}

async fn scrape(app: &Router, token: &str) -> String {
    let response = app
        .clone()
        .oneshot(request_with_bearer(Method::GET, "/metrics", token))
        .await
        .expect("metrics request");
    assert_eq!(response.status(), StatusCode::OK);
    common::body_text(response).await
}

/// A lazy PostgreSQL pool pointed at a TCP listener that accepts connections
/// but never sends a PostgreSQL handshake response. Queries block until either
/// the pool acquire timeout or the metrics refresh timeout fires. Returns the
/// pool and a counter of accepted connection attempts.
async fn hanging_pg_pool(
    acquire_timeout: Duration,
) -> (PgPool, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind hanging postgres listener");
    let addr = listener.local_addr().expect("hanging listener address");
    let connections = Arc::new(AtomicUsize::new(0));
    let accepted = Arc::clone(&connections);
    let accept_task = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            accepted.fetch_add(1, Ordering::SeqCst);
            held.push(stream);
        }
    });
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(acquire_timeout)
        .connect_lazy(&format!("postgres://rf:rf_dev_password@{addr}/rf_platform"))
        .expect("lazy hanging postgres pool");
    (pool, connections, accept_task)
}

#[tokio::test]
async fn metrics_is_404_when_disabled_or_token_is_missing_or_empty() {
    let _guard = serial_metrics_test().await;
    for config in [
        metrics_config(false, Some(TOKEN)),
        metrics_config(true, None),
        metrics_config(true, Some("")),
        metrics_config(true, Some("   ")),
    ] {
        let state = state_with_config(config.clone());
        let router = app(state);

        for method in [Method::GET, Method::POST, Method::HEAD, Method::PUT] {
            for request in [
                request(method.clone(), "/metrics"),
                request_with_bearer(method.clone(), "/metrics", TOKEN),
            ] {
                let response = router.clone().oneshot(request).await.expect("request");
                assert_eq!(
                    response.status(),
                    StatusCode::NOT_FOUND,
                    "config {enabled}/{token:?} must return 404 for {method}",
                    enabled = config.metrics_enabled,
                    token = config.metrics_bearer_token
                );
                assert_eq!(
                    response
                        .headers()
                        .get(CACHE_CONTROL)
                        .and_then(|value| value.to_str().ok()),
                    Some("no-store")
                );
                let body = common::body_text(response).await;
                assert!(
                    !body.contains("rf_http_requests_total")
                        && !body.contains("rf_sources_enabled_total"),
                    "404 response must not expose metrics: {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn metrics_requires_matching_bearer_token_and_never_leaks_it() {
    let _guard = serial_metrics_test().await;
    let state = state_with_config(metrics_config(true, Some(TOKEN)));
    let router = app(state);

    for authorization in [
        None,
        Some("Bearer wrong-token".to_string()),
        Some(format!("Bearer {TOKEN}x")),
        Some(format!("Basic {TOKEN}")),
        Some(format!("Bearer {}", &TOKEN[..TOKEN.len() - 1])),
        Some("Bearer".to_string()),
    ] {
        let mut builder = Request::builder().method(Method::GET).uri("/metrics");
        if let Some(value) = &authorization {
            builder = builder.header(AUTHORIZATION, value);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("services");
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "authorization {authorization:?} must be rejected"
        );
        assert!(
            response
                .headers()
                .get(WWW_AUTHENTICATE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("Bearer")),
            "401 must advertise the Bearer scheme"
        );
        let body = common::body_text(response).await;
        assert!(
            !body.contains(TOKEN),
            "401 body must not leak the token: {body}"
        );
        assert!(!body.contains("rf_http_requests_total"));
    }

    // RFC 7235 auth schemes are case-insensitive and allow runs of SP.
    for authorization in [format!("bearer {TOKEN}"), format!("Bearer    {TOKEN}")] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/metrics")
                    .header(AUTHORIZATION, authorization)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("request");
        assert_eq!(response.status(), StatusCode::OK);
        let body = common::body_text(response).await;
        assert!(
            !body.contains(TOKEN),
            "metrics output must never contain the bearer token"
        );
        assert!(!body.contains("Authorization"));
    }
}

#[test]
fn constant_time_comparison_handles_equal_and_unequal_inputs() {
    assert!(constant_time_eq(b"metrics-secret", b"metrics-secret"));
    assert!(!constant_time_eq(b"metrics-secret", b"metrics-secreu"));
    assert!(!constant_time_eq(
        b"metrics-secret",
        b"metrics-secret-extra"
    ));
    assert!(!constant_time_eq(b"metrics-secret", b"short"));
    assert!(constant_time_eq(b"", b""));
    assert!(!constant_time_eq(b"", b"x"));
    // Arbitrary byte lengths and high bytes are hashed to fixed 32-byte
    // digests before constant-time comparison.
    let long = vec![0xff_u8; 4096];
    assert!(constant_time_eq(&long, &long));
    assert!(!constant_time_eq(&long, &long[..4095]));
    assert!(constant_time_eq(&[0, 1, 2, 3], &[0, 1, 2, 3]));
    assert!(!constant_time_eq(&[0, 1, 2, 3], &[3, 2, 1, 0]));
}

#[tokio::test]
async fn metrics_headers_format_and_public_route_without_session() {
    let _guard = serial_metrics_test().await;
    let state = state_with_config(metrics_config(true, Some(TOKEN)));
    let router = app(state);

    let health = router
        .clone()
        .oneshot(request(Method::GET, "/health"))
        .await
        .expect("health request");
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(
        health
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
    assert_eq!(
        health
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );

    // No cookies or CSRF header: `/metrics` is public and gated only by bearer token.
    let response = router
        .clone()
        .oneshot(request_with_bearer(Method::GET, "/metrics", TOKEN))
        .await
        .expect("metrics request");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(METRICS_CONTENT_TYPE)
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = common::body_text(response).await;
    assert!(body.contains("# TYPE rf_http_requests_total counter"));
    assert!(body.contains("rf_http_requests_total{"));
    assert!(body.contains("rf_http_request_duration_seconds_bucket{"));

    // Only GET is accepted once a token is configured; other methods
    // (including HEAD, which axum's `get` would otherwise route to the GET
    // handler) return 405 without auth or metrics.
    for method in [Method::POST, Method::HEAD, Method::PUT] {
        for request in [
            request(method.clone(), "/metrics"),
            request_with_bearer(method.clone(), "/metrics", TOKEN),
        ] {
            let response = router
                .clone()
                .oneshot(request)
                .await
                .expect("non-get metrics");
            assert_eq!(
                response.status(),
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} must be rejected before auth"
            );
            assert_eq!(
                response
                    .headers()
                    .get(ALLOW)
                    .and_then(|value| value.to_str().ok()),
                Some("GET")
            );
            assert_eq!(
                response
                    .headers()
                    .get(CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("no-store")
            );
            let body = common::body_text(response).await;
            assert!(!body.contains("rf_http_requests_total"));
        }
    }
}

#[tokio::test]
async fn http_middleware_counts_method_route_status_and_histogram() {
    let _guard = serial_metrics_test().await;
    let state = state_with_config(metrics_config(true, Some(TOKEN)));

    let probe = Router::new()
        .route("/metrics-test/status/ok", get(|| async { StatusCode::OK }))
        .route(
            "/metrics-test/status/created",
            post(|| async { StatusCode::CREATED }),
        )
        .route(
            "/metrics-test/status/denied",
            get(|| async { StatusCode::FORBIDDEN }),
        )
        .route(
            "/metrics-test/status/missing",
            get(|| async { StatusCode::NOT_FOUND }),
        )
        .route(
            "/metrics-test/status/error",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            metrics::metrics_middleware,
        ))
        .with_state(state.clone());

    for request in [
        request(Method::GET, "/metrics-test/status/ok"),
        request(Method::POST, "/metrics-test/status/created"),
        request(Method::GET, "/metrics-test/status/denied"),
        request(Method::GET, "/metrics-test/status/missing"),
        request(Method::GET, "/metrics-test/status/error"),
        request(Method::GET, "/metrics-test/status/error"),
    ] {
        let response = probe.clone().oneshot(request).await.expect("probe");
        assert!(
            response.status().is_client_error()
                || response.status().is_server_error()
                || response.status().is_success()
        );
    }

    let body = scrape(&app(state), TOKEN).await;
    let samples = parse_samples(&body);

    let cases = [
        ("/metrics-test/status/ok", "GET", "200", 1.0),
        ("/metrics-test/status/created", "POST", "201", 1.0),
        ("/metrics-test/status/denied", "GET", "403", 1.0),
        ("/metrics-test/status/missing", "GET", "404", 1.0),
        ("/metrics-test/status/error", "GET", "500", 2.0),
    ];
    for (route, method, status, expected) in cases {
        let value = find_sample(
            &samples,
            "rf_http_requests_total",
            &[("method", method), ("route", route), ("status", status)],
        )
        .unwrap_or_else(|| panic!("missing counter for {method} {route} {status}"))
        .value;
        assert_eq!(value, expected, "{method} {route} {status}");
    }
    // Counter labels are strictly method/route/status: no user, IP, query, or body.
    for sample in samples
        .iter()
        .filter(|sample| sample.name == "rf_http_requests_total")
    {
        let keys: Vec<&str> = sample.labels.keys().map(String::as_str).collect();
        assert_eq!(keys, ["method", "route", "status"]);
    }

    // Histogram buckets match the configured boundaries and expose sum/count.
    let histogram_route = "/metrics-test/status/ok";
    let expected_buckets = ["0.05", "0.1", "0.25", "0.5", "1", "2.5", "5", "10"];
    assert_eq!(HTTP_DURATION_BUCKETS.len(), expected_buckets.len());
    let mut bucket_values = Vec::new();
    for boundary in expected_buckets {
        let sample = find_sample(
            &samples,
            "rf_http_request_duration_seconds_bucket",
            &[
                ("method", "GET"),
                ("route", histogram_route),
                ("le", boundary),
            ],
        )
        .unwrap_or_else(|| panic!("missing histogram bucket le={boundary}"));
        bucket_values.push(sample.value);
    }
    assert_eq!(
        find_sample(
            &samples,
            "rf_http_request_duration_seconds_bucket",
            &[
                ("method", "GET"),
                ("route", histogram_route),
                ("le", "+Inf"),
            ],
        )
        .expect("+Inf bucket")
        .value,
        1.0
    );
    assert!(bucket_values.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(
        find_sample(
            &samples,
            "rf_http_request_duration_seconds_count",
            &[("method", "GET"), ("route", histogram_route)],
        )
        .expect("histogram count")
        .value,
        1.0
    );
    assert!(
        find_sample(
            &samples,
            "rf_http_request_duration_seconds_sum",
            &[("method", "GET"), ("route", histogram_route)],
        )
        .is_some()
    );
    assert!(body.contains("# TYPE rf_http_request_duration_seconds histogram"));
}

#[tokio::test]
async fn http_metrics_normalize_routes_and_never_include_query_ip_or_secrets() {
    let _guard = serial_metrics_test().await;
    let state = state_with_config(metrics_config(true, Some(TOKEN)));
    let router = app(state.clone());

    let query_secret = "SEKRET_QUERY_VALUE";
    let query_token = "SEKRET_TOKEN_VALUE";
    let bearer_secret = "SEKRET_FEED_TOKEN_123";
    let forwarded_ip = "198.51.100.77";

    let mut health_request = Request::builder()
        .method(Method::GET)
        .uri(format!("/health?q={query_secret}&token={query_token}"))
        .header("x-forwarded-for", forwarded_ip)
        .body(Body::empty())
        .expect("request");
    health_request
        .headers_mut()
        .insert("x-custom-secret", HeaderValue::from_static("SEKRET_HEADER"));
    let response = router
        .clone()
        .oneshot(health_request)
        .await
        .expect("health");
    assert_eq!(response.status(), StatusCode::OK);

    for path in [
        format!("/api/v1/feeds/watchdogs/rfwf_{bearer_secret}.atom?token={query_token}"),
        "/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000?q=sekret".to_string(),
        "/api/v1/stations/4242/history".to_string(),
        "/api/v1/bts/overrides/uke:0123456789abcdef".to_string(),
        "/api/v1/bts/overrides/cell:700".to_string(),
    ] {
        let _ = router
            .clone()
            .oneshot(request(Method::GET, &path))
            .await
            .expect("route request");
    }

    let body = scrape(&router, TOKEN).await;
    for forbidden in [
        query_secret,
        query_token,
        bearer_secret,
        forwarded_ip,
        "SEKRET_HEADER",
        TOKEN,
    ] {
        assert!(
            !body.contains(forbidden),
            "metrics output must not contain {forbidden:?}"
        );
    }
    assert!(
        body.contains("route=\"/api/v1/feeds/watchdogs/[redacted].atom\""),
        "feed token route must be masked"
    );
    assert!(body.contains("route=\"/api/v1/admin/users/:id\""));
    assert!(body.contains("route=\"/api/v1/stations/:id/history\""));
    assert!(body.contains("route=\"/api/v1/bts/overrides/:id\""));
    assert!(!body.contains("550e8400-e29b-41d4-a716-446655440000"));
    assert!(!body.contains("uke:0123456789abcdef"));
    assert!(!body.contains("cell:700"));
    assert!(body.contains("route=\"/health\""));
    assert!(!body.contains("route=\"/health?"));

    // `/metrics` scrapes themselves are excluded from HTTP series.
    assert!(
        !body.contains("route=\"/metrics\""),
        "metrics endpoint must not count its own scrape"
    );
    for sample in parse_samples(&body)
        .into_iter()
        .filter(|sample| sample.name.starts_with("rf_http_"))
    {
        assert!(
            !sample.labels.contains_key("user")
                && !sample.labels.contains_key("user_id")
                && !sample.labels.contains_key("ip")
                && !sample.labels.contains_key("query"),
            "unexpected high-cardinality label on {}: {:?}",
            sample.name,
            sample.labels
        );
    }
}

#[tokio::test]
async fn route_cardinality_is_capped_and_overflow_maps_to_other() {
    let _guard = serial_metrics_test().await;
    let state = state_with_route_limit(metrics_config(true, Some(TOKEN)), 2);
    let router = app(state.clone());

    for path in [
        "/metrics-test/cap/alpha",
        "/metrics-test/cap/beta",
        "/metrics-test/cap/gamma",
        "/metrics-test/cap/delta",
    ] {
        let response = router
            .clone()
            .oneshot(request(Method::GET, path))
            .await
            .expect("request");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    let body = scrape(&router, TOKEN).await;
    assert!(
        body.contains("route=\"/metrics-test/cap/alpha\""),
        "first route label should be kept"
    );
    assert!(body.contains("route=\"/metrics-test/cap/beta\""));
    assert!(
        !body.contains("/metrics-test/cap/gamma") && !body.contains("/metrics-test/cap/delta"),
        "overflowing routes must not create labels"
    );
    let other = sample_value(
        &body,
        "rf_http_requests_total",
        &[("method", "GET"), ("route", "other"), ("status", "404")],
    )
    .expect("overflow routes must map to route=\"other\"");
    assert_eq!(other, 2.0);
}

#[tokio::test]
async fn request_log_dropped_total_reflects_handle_counter() {
    let _guard = serial_metrics_test().await;
    let mut state = state_with_config(metrics_config(true, Some(TOKEN)));
    let (handle, rx) = RequestLogHandle::channel(1);
    let entry = ApiRequestLogEntry {
        created_at: Utc::now(),
        user_id: None,
        username: None,
        method: "GET".to_string(),
        route: "/metrics-test/dropped".to_string(),
        query: None,
        query_keys: Vec::new(),
        status: 200,
        duration_ms: 1,
        response_bytes: None,
        source_ip: None,
        user_agent: None,
    };
    handle.try_record(entry.clone());
    handle.try_record(entry.clone());
    drop(rx);
    handle.try_record(entry);
    assert_eq!(handle.dropped(), 1);
    state.request_log = handle;

    let body = scrape(&app(state), TOKEN).await;
    assert_eq!(
        sample_value(&body, "rf_request_log_dropped_total", &[]),
        Some(1.0)
    );
    assert!(body.contains("# TYPE rf_request_log_dropped_total counter"));
    assert!(body.contains("rf_request_log_dropped_total"));
}

#[tokio::test]
async fn metrics_survives_unreachable_database_and_still_returns_200() {
    let _guard = serial_metrics_test().await;
    let handle = metrics::install_recorder().expect("install recorder");
    let mut state = AppState::for_test_unreachable();
    state.config = Arc::new(metrics_config(true, Some(TOKEN)));
    state.metrics = Some(MetricsState::new(handle));
    let router = app(state);

    let health = router
        .clone()
        .oneshot(request(Method::GET, "/health"))
        .await
        .expect("health");
    assert_eq!(health.status(), StatusCode::OK);

    let started = std::time::Instant::now();
    let response = router
        .clone()
        .oneshot(request_with_bearer(Method::GET, "/metrics", TOKEN))
        .await
        .expect("metrics");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(METRICS_CONTENT_TYPE)
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "metrics scrape must not hang when the database is down"
    );
    let body = common::body_text(response).await;
    assert!(body.contains("route=\"/health\""));
    assert!(body.contains("rf_request_log_dropped_total"));
}

#[tokio::test]
async fn gauge_refresh_cache_skips_within_15s_and_refreshes_after_expiry() {
    let _guard = serial_metrics_test().await;
    let handle = metrics::install_recorder().expect("install recorder");
    let metrics_state = MetricsState::new(handle);
    let (pool, connections, accept_task) = hanging_pg_pool(Duration::from_millis(25)).await;

    let t0 = Utc
        .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
        .single()
        .expect("timestamp");

    metrics_state.refresh_gauges_if_stale(&pool, t0).await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    let after_first = connections.load(Ordering::SeqCst);
    assert!(
        after_first > 0,
        "first refresh must attempt database queries"
    );

    // Within the 15s TTL the injected clock skips the refresh entirely.
    metrics_state
        .refresh_gauges_if_stale(&pool, t0 + chrono::Duration::seconds(14))
        .await;
    metrics_state
        .refresh_gauges_if_stale(&pool, t0 + chrono::Duration::milliseconds(14_999))
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(
        connections.load(Ordering::SeqCst),
        after_first,
        "cache hit must not query the database"
    );

    // The 15s boundary is stale and attempts a fresh refresh.
    metrics_state
        .refresh_gauges_if_stale(&pool, t0 + chrono::Duration::seconds(15))
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(
        connections.load(Ordering::SeqCst) > after_first,
        "expired cache must query the database again"
    );

    accept_task.abort();
}

#[tokio::test]
async fn gauge_refresh_cache_rollback_refreshes_and_restarts_15s_window() {
    let _guard = serial_metrics_test().await;
    let handle = metrics::install_recorder().expect("install recorder");
    let metrics_state = MetricsState::new(handle);
    let (pool, connections, accept_task) = hanging_pg_pool(Duration::from_millis(25)).await;

    let t0 = Utc
        .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
        .single()
        .expect("timestamp");
    metrics_state.refresh_gauges_if_stale(&pool, t0).await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    let after_initial = connections.load(Ordering::SeqCst);
    assert!(after_initial > 0, "initial refresh must query the database");

    // Rolling the clock back 5s must not pin the cache: it is stale and
    // refreshes, overwriting the cached timestamp with the rolled-back clock.
    let rolled_back = t0 - chrono::Duration::seconds(5);
    metrics_state
        .refresh_gauges_if_stale(&pool, rolled_back)
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    let after_rollback = connections.load(Ordering::SeqCst);
    assert!(
        after_rollback > after_initial,
        "clock rollback must trigger a fresh database attempt"
    );

    // The new 15s window is anchored at the rolled-back timestamp.
    metrics_state
        .refresh_gauges_if_stale(&pool, rolled_back + chrono::Duration::seconds(14))
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(
        connections.load(Ordering::SeqCst),
        after_rollback,
        "cache must stay fresh for 15s after the rolled-back refresh"
    );

    metrics_state
        .refresh_gauges_if_stale(&pool, rolled_back + chrono::Duration::seconds(15))
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(
        connections.load(Ordering::SeqCst) > after_rollback,
        "15s after the rolled-back attempt must refresh again"
    );

    accept_task.abort();
}

#[tokio::test]
async fn metrics_refresh_timeout_still_returns_200_and_caches_the_attempt() {
    let _guard = serial_metrics_test().await;
    let handle = metrics::install_recorder().expect("install recorder");
    let (pool, connections, accept_task) = hanging_pg_pool(Duration::from_secs(10)).await;
    let mut state = AppState::for_test();
    state.config = Arc::new(metrics_config(true, Some(TOKEN)));
    state.db = pool;
    state.metrics =
        Some(MetricsState::new(handle).with_gauge_refresh_timeout(Duration::from_millis(120)));
    let router = app(state);

    let health = router
        .clone()
        .oneshot(request(Method::GET, "/health"))
        .await
        .expect("health");
    assert_eq!(health.status(), StatusCode::OK);

    let started = std::time::Instant::now();
    let response = router
        .clone()
        .oneshot(request_with_bearer(Method::GET, "/metrics", TOKEN))
        .await
        .expect("metrics");
    let elapsed = started.elapsed();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(METRICS_CONTENT_TYPE)
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert!(
        elapsed >= Duration::from_millis(80),
        "refresh must wait for the timeout before rendering: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "timeout must bound the scrape: {elapsed:?}"
    );
    let body = common::body_text(response).await;
    assert!(body.contains("route=\"/health\""));
    assert!(body.contains("# TYPE rf_request_log_dropped_total counter"));

    tokio::time::sleep(Duration::from_millis(10)).await;
    let after_timeout = connections.load(Ordering::SeqCst);
    assert!(
        after_timeout > 0,
        "refresh must have attempted the database"
    );

    // The timed-out attempt is cached for 15s; a second scrape must not start
    // another hanging database connection.
    let response = router
        .oneshot(request_with_bearer(Method::GET, "/metrics", TOKEN))
        .await
        .expect("second metrics");
    assert_eq!(response.status(), StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(
        connections.load(Ordering::SeqCst),
        after_timeout,
        "cached scrape must not open another database connection"
    );
    accept_task.abort();
}

#[tokio::test]
async fn gauge_refresh_constants_and_task9_backup_hook_are_usable() {
    let _guard = serial_metrics_test().await;
    assert_eq!(GAUGE_REFRESH_INTERVAL, Duration::from_secs(60));
    assert_eq!(GAUGE_CACHE_TTL, Duration::from_secs(15));
    assert_eq!(
        BACKUP_LAST_SUCCESS_METRIC,
        "rf_backup_last_success_timestamp_seconds"
    );

    let fixed = Utc
        .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
        .single()
        .expect("timestamp");
    let handle = metrics::install_recorder().expect("install recorder");
    record_backup_last_success("POSTGIS", fixed);
    let rendered = handle.render();
    assert_eq!(
        sample_value(
            &rendered,
            BACKUP_LAST_SUCCESS_METRIC,
            &[("kind", "POSTGIS")]
        ),
        Some(fixed.timestamp() as f64)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gauges_report_seeded_sources_workers_ingest_and_pending_alerts(pool: PgPool) {
    let _guard = serial_metrics_test().await;
    let state = state_with_db(pool.clone(), metrics_config(true, Some(TOKEN)));
    let router = app(state);

    let now = Utc::now();

    // Sources: enabled+approved only; SLO source_state rules (never attempted
    // is untried, not stale; failed/no-success is stale; age uses runtime or
    // catalog threshold).
    sqlx::query("UPDATE source_catalog SET enabled = false")
        .execute(&pool)
        .await
        .expect("disable seeded sources");

    let insert_source = |key: &'static str, enabled: bool, license: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO source_catalog
                     (key, name, category, enabled, license_status, data_freshness,
                      stale_after_secs)
                 VALUES ($1, $2, 'UKE_PL', $3, $4, 'DAILY', 3600)",
            )
            .bind(key)
            .bind(format!("Metrics source {key}"))
            .bind(enabled)
            .bind(license)
            .execute(&pool)
            .await
            .expect("insert source catalog row");
        }
    };
    insert_source("METRICS_FRESH", true, "approved").await;
    insert_source("METRICS_STALE_OLD", true, "approved").await;
    insert_source("METRICS_STALE_NONE", true, "approved").await;
    insert_source("METRICS_UNTRIED", true, "approved").await;
    insert_source("METRICS_DISABLED", false, "approved").await;
    insert_source("METRICS_PENDING", true, "pending").await;

    let set_freshness = |key: &'static str,
                         last_success: Option<chrono::DateTime<Utc>>,
                         last_attempt: Option<chrono::DateTime<Utc>>| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO source_freshness
                     (source_key, last_success_at, last_attempt_at, stale_after_secs)
                 VALUES ($1, $2, $3, NULL)",
            )
            .bind(key)
            .bind(last_success)
            .bind(last_attempt)
            .execute(&pool)
            .await
            .expect("insert source freshness row");
        }
    };
    set_freshness(
        "METRICS_FRESH",
        Some(now - chrono::Duration::seconds(60)),
        Some(now - chrono::Duration::seconds(60)),
    )
    .await;
    set_freshness(
        "METRICS_STALE_OLD",
        Some(now - chrono::Duration::hours(2)),
        Some(now - chrono::Duration::hours(2)),
    )
    .await;
    set_freshness(
        "METRICS_STALE_NONE",
        None,
        Some(now - chrono::Duration::minutes(1)),
    )
    .await;
    set_freshness("METRICS_UNTRIED", None, None).await;

    // Workers: reuse /admin/workers + SLO health evaluation.
    sqlx::query("DELETE FROM worker_runs")
        .execute(&pool)
        .await
        .expect("clear worker runs");
    sqlx::query("DELETE FROM worker_heartbeats")
        .execute(&pool)
        .await
        .expect("clear heartbeats");
    sqlx::query("DELETE FROM worker_catalog")
        .execute(&pool)
        .await
        .expect("clear workers");
    let insert_worker = |worker: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO worker_catalog
                     (worker, category, data_category, worker_kind, fetch_mode,
                      deployment_kind, health_mode, priority, enabled)
                 VALUES ($1, 'DERIVED', 'ANALYTICS', 'DERIVED', 'COMPUTE',
                         'service', 'interval', 10, true)",
            )
            .bind(worker)
            .execute(&pool)
            .await
            .expect("insert worker catalog");
        }
    };
    for worker in [
        "metrics_worker_healthy",
        "metrics_worker_unhealthy",
        "metrics_worker_unknown",
        "metrics_worker_never",
    ] {
        insert_worker(worker).await;
    }
    let insert_heartbeat =
        |worker: &'static str,
         status: &'static str,
         expected: Option<i32>,
         last_success: Option<chrono::DateTime<Utc>>| {
            let pool = pool.clone();
            async move {
                sqlx::query(
                    "INSERT INTO worker_heartbeats
                     (worker, status, expected_interval_secs, last_started_at,
                      last_finished_at, last_success_at, last_error, items_seen,
                      items_changed)
                 VALUES ($1, $2, $3, $4, $4, $4, NULL, 0, 0)",
                )
                .bind(worker)
                .bind(status)
                .bind(expected)
                .bind(last_success)
                .execute(&pool)
                .await
                .expect("insert worker heartbeat");
            }
        };
    insert_heartbeat(
        "metrics_worker_healthy",
        "OK",
        Some(60),
        Some(now - chrono::Duration::seconds(10)),
    )
    .await;
    insert_heartbeat(
        "metrics_worker_unhealthy",
        "OK",
        Some(60),
        Some(now - chrono::Duration::minutes(10)),
    )
    .await;
    insert_heartbeat(
        "metrics_worker_unknown",
        "UNKNOWN",
        Some(0),
        Some(now - chrono::Duration::seconds(10)),
    )
    .await;

    // Ingest runs within the 24h SLO window; the old row must be excluded.
    sqlx::query("DELETE FROM ingest_runs")
        .execute(&pool)
        .await
        .expect("clear ingest runs");
    let insert_ingest = |status: &'static str, started_at: chrono::DateTime<Utc>| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO ingest_runs (source_type, status, started_at)
                 VALUES ('METRICS_TEST', $1, $2)",
            )
            .bind(status)
            .bind(started_at)
            .execute(&pool)
            .await
            .expect("insert ingest run");
        }
    };
    insert_ingest("SUCCEEDED", now - chrono::Duration::hours(1)).await;
    insert_ingest("SUCCEEDED", now - chrono::Duration::hours(2)).await;
    insert_ingest("FAILED", now - chrono::Duration::hours(3)).await;
    insert_ingest("RUNNING", now - chrono::Duration::hours(4)).await;
    insert_ingest("SUCCEEDED", now - chrono::Duration::hours(25)).await;

    // Pending alert events.
    sqlx::query("DELETE FROM alert_events")
        .execute(&pool)
        .await
        .expect("clear alerts");
    let user_id = common::seed_user(
        &pool,
        "metrics-gauge-user",
        "metrics gauge password",
        Role::User,
        true,
    )
    .await;
    let watchdog_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (user_id, channel_type, target_endpoint, teryt_code, name)
         VALUES ($1, 'DISCORD_WEBHOOK', 'https://example.test/hook', '071100', 'Metrics watchdog')
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");
    for (index, status) in ["PENDING", "PENDING", "SENT"].into_iter().enumerate() {
        let dedupe = format!("{:064x}", index + 1);
        sqlx::query(
            "INSERT INTO alert_events
                 (watchdog_id, user_id, event_type, entity_type, entity_id, title,
                  body, payload, dedupe_key, status)
             VALUES ($1, $2, 'STATION_NEW', 'STATION', $3, 'Metrics alert',
                     'Body', '{}'::jsonb, $4, $5)",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(format!("station-{index}"))
        .bind(dedupe)
        .bind(status)
        .execute(&pool)
        .await
        .expect("insert alert event");
    }

    // Migration 0057 creates backup_runs; an empty table emits 0 for both
    // kinds so the stale-backup alert fires when no successful run exists.
    let backup_table: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('public.backup_runs')::text")
            .fetch_one(&pool)
            .await
            .expect("check backup_runs table");
    assert_eq!(backup_table.as_deref(), Some("backup_runs"));

    let body = scrape(&router, TOKEN).await;

    assert_eq!(
        sample_value(&body, "rf_sources_enabled_total", &[]),
        Some(4.0)
    );
    assert_eq!(
        sample_value(&body, "rf_sources_stale_total", &[]),
        Some(2.0)
    );
    for (state_name, expected) in [
        ("healthy", 1.0),
        ("unhealthy", 1.0),
        ("unknown", 1.0),
        ("never_run", 1.0),
    ] {
        assert_eq!(
            sample_value(&body, "rf_workers_total", &[("state", state_name)]),
            Some(expected),
            "worker state {state_name}"
        );
    }
    for (status, expected) in [("SUCCEEDED", 2.0), ("FAILED", 1.0), ("RUNNING", 1.0)] {
        assert_eq!(
            sample_value(&body, "rf_ingest_runs_24h", &[("status", status)]),
            Some(expected),
            "ingest status {status}"
        );
    }
    assert_eq!(
        sample_value(&body, "rf_alert_events_pending_total", &[]),
        Some(2.0)
    );
    for kind in ["POSTGIS", "SEAWEEDFS"] {
        assert_eq!(
            sample_value(&body, BACKUP_LAST_SUCCESS_METRIC, &[("kind", kind)]),
            Some(0.0),
            "missing successful {kind} backup must report 0"
        );
    }

    // Gauge labels stay low-cardinality (no source/worker names or user data).
    assert!(!body.contains("METRICS_FRESH"));
    assert!(!body.contains("metrics_worker_healthy"));
    assert!(!body.contains("metrics-gauge-user"));
    assert!(!body.contains(watchdog_id.to_string().as_str()));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backup_gauges_report_latest_success_per_kind_and_zero_when_missing(pool: PgPool) {
    let _guard = serial_metrics_test().await;
    let handle = metrics::install_recorder().expect("install recorder");
    let now = Utc
        .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
        .single()
        .expect("timestamp");

    sqlx::query("DELETE FROM backup_runs")
        .execute(&pool)
        .await
        .expect("clear backup runs");

    let insert_run = |kind: &'static str, status: &'static str, finished: chrono::DateTime<Utc>| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO backup_runs
                     (backup_kind, status, started_at, finished_at, size_bytes, error)
                 VALUES ($1, $2, $3 - interval '5 minutes', $3, 1024, NULL)",
            )
            .bind(kind)
            .bind(status)
            .bind(finished)
            .execute(&pool)
            .await
            .expect("insert backup run");
        }
    };

    let latest_postgis_success = now - chrono::Duration::hours(2);
    insert_run("POSTGIS", "SUCCESS", now - chrono::Duration::hours(10)).await;
    insert_run("POSTGIS", "SUCCESS", latest_postgis_success).await;
    // Newer failures and a never-succeeded kind must not change the latest
    // SUCCESS timestamp; a never-succeeded kind reports 0.
    insert_run("POSTGIS", "FAILED", now - chrono::Duration::hours(1)).await;
    insert_run("SEAWEEDFS", "FAILED", now - chrono::Duration::minutes(30)).await;

    metrics::collect_backup_gauges(&pool, now).await;
    let rendered = handle.render();
    assert_eq!(
        sample_value(
            &rendered,
            BACKUP_LAST_SUCCESS_METRIC,
            &[("kind", "POSTGIS")]
        ),
        Some(latest_postgis_success.timestamp() as f64)
    );
    assert_eq!(
        sample_value(
            &rendered,
            BACKUP_LAST_SUCCESS_METRIC,
            &[("kind", "SEAWEEDFS")]
        ),
        Some(0.0)
    );
}
