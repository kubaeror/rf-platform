pub mod auth;
pub mod config;
pub mod error;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::get;
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

pub use auth::{
    CSRF_COOKIE, SESSION_COOKIE, clear_cookie, cookie_value, csrf_cookie, hash_password,
    hash_token, new_csrf_token, new_token, session_cookie, validate_csrf, verify_password,
};
pub use config::ApiConfig;
pub use error::ApiError;

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    pub redis: deadpool_redis::Pool,
    pub config: Arc<ApiConfig>,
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

    fn from_config(config: Arc<ApiConfig>) -> Self {
        Self {
            db: sqlx::postgres::PgPoolOptions::new()
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy(&config.database_url)
                .expect("lazy postgres pool"),
            redis: deadpool_redis::Config::from_url(&config.redis_url)
                .create_pool(Some(deadpool_redis::Runtime::Tokio1))
                .expect("redis pool"),
            config,
        }
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .with_state(state)
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
}

async fn health() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn ready(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let check = async {
        sqlx::query("SELECT 1").execute(&state.db).await?;
        let mut conn = state.redis.get().await.map_err(|e| anyhow::anyhow!(e))?;
        deadpool_redis::redis::cmd("PING")
            .query_async::<String>(&mut conn)
            .await?;
        Ok::<(), anyhow::Error>(())
    };

    match tokio::time::timeout(Duration::from_secs(2), check).await {
        Ok(Ok(())) => Ok(Json(json!({"status": "ready", "db": "ok", "redis": "ok"}))),
        _ => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "not_ready"})),
        )),
    }
}
