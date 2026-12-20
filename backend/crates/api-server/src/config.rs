use std::fmt::Display;
use std::net::SocketAddr;
use std::str::FromStr;

use anyhow::{Context, Result};

/// Deployment environment selected by `RF_ENV`. Production enables fail-closed
/// validation so an unsafe configuration stops the process at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    /// Parse `RF_ENV`. The value is case-insensitive; anything other than
    /// `development` or `production` is a startup error.
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            other => anyhow::bail!("RF_ENV must be development or production, got {other:?}"),
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

/// Runtime configuration for the API server, loaded from the environment.
#[derive(Clone)]
pub struct ApiConfig {
    pub database_url: String,
    pub redis_url: String,
    pub bind: SocketAddr,
    pub cookie_secure: bool,
    pub session_ttl_days: i64,
    pub login_max_attempts: u32,
    pub login_window_secs: u64,
    /// Dev-only escape hatch for private WebSDR receiver URLs. The worker
    /// re-validates every DNS answer and redirect hop with the same flag.
    pub websdr_allow_private: bool,
    pub environment: Environment,
    /// Whether the API request log middleware and background writer/pruner
    /// run. Defaults to `true` for the server (`from_env`); test states use
    /// `false` so unit/integration tests never require a writer task or DB
    /// unless they explicitly opt in.
    pub api_request_log_enabled: bool,
    /// Request log retention in days, clamped to `1..=365`. Defaults to 30.
    pub api_request_log_retention_days: i64,
    /// Bounded request log channel capacity, clamped to `64..=16384`.
    /// Defaults to 1024. Full queues drop entries without blocking requests.
    pub api_request_log_queue_capacity: usize,
    /// Whether Prometheus metrics collection and the `/metrics` route are
    /// enabled (`METRICS_ENABLED`). Defaults to `true` for the server; test
    /// constructors keep it `false` so existing tests need no recorder/token.
    /// The endpoint still returns 404 unless `metrics_bearer_token` is set.
    pub metrics_enabled: bool,
    /// Optional bearer token protecting `GET /metrics`
    /// (`METRICS_BEARER_TOKEN`). Empty/unset disables the endpoint with 404.
    /// Redacted in `Debug` and never logged.
    pub metrics_bearer_token: Option<String>,
    /// Optional public frontend/API origin used for absolute links in the
    /// Atom alert feed (`PUBLIC_BASE_URL`). When unset, feed links stay
    /// relative paths. The watchdog has its own validated copy of this
    /// variable for alert deep links.
    pub public_base_url: Option<String>,
    /// WebPush VAPID public key (`WEBPUSH_VAPID_PUBLIC_KEY`). Served to
    /// authenticated clients only when WebPush is enabled.
    pub webpush_public_key: Option<String>,
    /// WebPush VAPID private key (`WEBPUSH_VAPID_PRIVATE_KEY`). The API only
    /// reports whether WebPush is enabled; the key is never returned or
    /// logged and is redacted in `Debug`.
    pub webpush_private_key: Option<String>,
    /// WebPush VAPID subject (`WEBPUSH_SUBJECT`, usually a `mailto:` URI).
    pub webpush_subject: Option<String>,
}

impl std::fmt::Debug for ApiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiConfig")
            .field("database_url", &"<redacted>")
            .field("redis_url", &"<redacted>")
            .field("bind", &self.bind)
            .field("cookie_secure", &self.cookie_secure)
            .field("session_ttl_days", &self.session_ttl_days)
            .field("login_max_attempts", &self.login_max_attempts)
            .field("login_window_secs", &self.login_window_secs)
            .field("websdr_allow_private", &self.websdr_allow_private)
            .field("environment", &self.environment)
            .field("api_request_log_enabled", &self.api_request_log_enabled)
            .field(
                "api_request_log_retention_days",
                &self.api_request_log_retention_days,
            )
            .field(
                "api_request_log_queue_capacity",
                &self.api_request_log_queue_capacity,
            )
            .field("metrics_enabled", &self.metrics_enabled)
            .field(
                "metrics_bearer_token",
                &self.metrics_bearer_token.as_ref().map(|_| "<redacted>"),
            )
            .field("public_base_url", &self.public_base_url)
            .field("webpush_public_key", &self.webpush_public_key)
            .field(
                "webpush_private_key",
                &self.webpush_private_key.as_ref().map(|_| "<redacted>"),
            )
            .field("webpush_subject", &self.webpush_subject)
            .finish()
    }
}

impl ApiConfig {
    pub fn from_env() -> Result<Self> {
        let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL must be set")?;
        let redis_url = std::env::var("REDIS_URL").context("REDIS_URL must be set")?;

        let bind_raw = env_string("API_BIND").unwrap_or_else(|| "0.0.0.0:8080".to_string());
        let bind = bind_raw
            .parse()
            .with_context(|| format!("API_BIND must be a socket address, got {bind_raw:?}"))?;

        let environment = environment_from_env()?;
        let (
            api_request_log_enabled,
            api_request_log_retention_days,
            api_request_log_queue_capacity,
        ) = parse_request_log_env(
            env_string("API_REQUEST_LOG_ENABLED").as_deref(),
            env_string("API_REQUEST_LOG_RETENTION_DAYS").as_deref(),
            env_string("API_REQUEST_LOG_QUEUE_CAPACITY").as_deref(),
        )?;
        let (metrics_enabled, metrics_bearer_token) = parse_metrics_env(
            env_string("METRICS_ENABLED").as_deref(),
            env_string("METRICS_BEARER_TOKEN").as_deref(),
        )?;

        let config = Self {
            database_url,
            redis_url,
            bind,
            cookie_secure: env_bool("COOKIE_SECURE")?.unwrap_or(false),
            session_ttl_days: env_parse("SESSION_TTL_DAYS")?.unwrap_or(30),
            login_max_attempts: env_parse("LOGIN_MAX_ATTEMPTS")?.unwrap_or(5),
            login_window_secs: env_parse("LOGIN_WINDOW_SECS")?.unwrap_or(900),
            websdr_allow_private: env_bool("WEBSDR_ALLOW_PRIVATE")?.unwrap_or(false),
            environment,
            api_request_log_enabled,
            api_request_log_retention_days,
            api_request_log_queue_capacity,
            metrics_enabled,
            metrics_bearer_token,
            public_base_url: env_string("PUBLIC_BASE_URL")
                .map(|value| value.trim().trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty()),
            webpush_public_key: trimmed_env("WEBPUSH_VAPID_PUBLIC_KEY"),
            webpush_private_key: trimmed_env("WEBPUSH_VAPID_PRIVATE_KEY"),
            webpush_subject: trimmed_env("WEBPUSH_SUBJECT"),
        };
        config.validate_for_environment()?;
        if config.metrics_enabled && config.metrics_bearer_token.is_none() {
            // Never log the token; an unset/empty token simply makes the
            // endpoint invisible (404) instead of failing startup.
            tracing::warn!(
                "METRICS_ENABLED is true but METRICS_BEARER_TOKEN is unset or empty; /metrics returns 404"
            );
        }
        if (config.webpush_public_key.is_some() || config.webpush_private_key.is_some())
            && !config.webpush_enabled()
        {
            // Never log the key values; an incomplete or malformed pair simply
            // leaves WebPush disabled and makes the config endpoint report
            // `enabled: false`.
            tracing::warn!(
                "WebPush VAPID configuration is incomplete or invalid; WebPush is disabled"
            );
        }
        Ok(config)
    }

    /// Trimmed, non-empty metrics bearer token when the metrics endpoint and
    /// HTTP metrics middleware are active (`METRICS_ENABLED` is true and a
    /// non-empty token is configured). The endpoint and middleware share this
    /// helper so token normalization cannot drift between them.
    pub fn metrics_token(&self) -> Option<&str> {
        if !self.metrics_enabled {
            return None;
        }
        self.metrics_bearer_token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty())
    }

    /// Whether the metrics endpoint and HTTP metrics middleware are active:
    /// `METRICS_ENABLED` must be true and a non-empty bearer token configured.
    pub fn metrics_active(&self) -> bool {
        self.metrics_token().is_some()
    }

    /// Whether WebPush registration is available. Both the public and private
    /// VAPID keys must be present and the public key must be a plausible
    /// base64url uncompressed P-256 key (>= 80 characters).
    pub fn webpush_enabled(&self) -> bool {
        let Some(public_key) = self
            .webpush_public_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return false;
        };
        let Some(private_key) = self
            .webpush_private_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return false;
        };
        valid_vapid_public_key(public_key) && valid_vapid_private_key(private_key)
    }

    /// Reject configurations that are unsafe for the selected environment and
    /// numeric limits that are out of range. `from_env` calls this after
    /// building the config so an invalid deployment never starts.
    pub fn validate_for_environment(&self) -> Result<()> {
        if self.environment.is_production() {
            anyhow::ensure!(
                self.cookie_secure,
                "COOKIE_SECURE must be true when RF_ENV=production"
            );
            anyhow::ensure!(
                !self.websdr_allow_private,
                "WEBSDR_ALLOW_PRIVATE must be false when RF_ENV=production"
            );
        }

        anyhow::ensure!(
            (1..=365).contains(&self.session_ttl_days),
            "SESSION_TTL_DAYS must be between 1 and 365, got {}",
            self.session_ttl_days
        );
        anyhow::ensure!(
            (1..=100).contains(&self.login_max_attempts),
            "LOGIN_MAX_ATTEMPTS must be between 1 and 100, got {}",
            self.login_max_attempts
        );
        anyhow::ensure!(
            (60..=86400).contains(&self.login_window_secs),
            "LOGIN_WINDOW_SECS must be between 60 and 86400, got {}",
            self.login_window_secs
        );

        Ok(())
    }

    /// Configuration for tests: never reads process environment variables.
    pub fn for_test() -> Self {
        Self {
            database_url: "postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform".to_string(),
            redis_url: "redis://127.0.0.1:6379".to_string(),
            bind: "0.0.0.0:8080".parse().expect("valid test bind address"),
            cookie_secure: false,
            session_ttl_days: 30,
            login_max_attempts: 5,
            login_window_secs: 900,
            websdr_allow_private: false,
            environment: Environment::Development,
            api_request_log_enabled: false,
            api_request_log_retention_days: DEFAULT_API_REQUEST_LOG_RETENTION_DAYS,
            api_request_log_queue_capacity: DEFAULT_API_REQUEST_LOG_QUEUE_CAPACITY,
            metrics_enabled: false,
            metrics_bearer_token: None,
            public_base_url: None,
            webpush_public_key: None,
            webpush_private_key: None,
            webpush_subject: None,
        }
    }

    /// Test configuration with an explicit Redis URL.
    ///
    /// `for_test()` deliberately ignores the process environment; DB tests use
    /// this constructor so they can honor `REDIS_URL`.
    pub fn for_test_with_redis(redis_url: impl Into<String>) -> Self {
        Self {
            redis_url: redis_url.into(),
            ..Self::for_test()
        }
    }
}

/// Read `RF_ENV`, distinguishing an unset variable from an explicitly empty
/// value. An empty `RF_ENV=` is an invalid deployment value, not "unset": a
/// blank assignment must fail startup instead of silently selecting
/// development defaults in production.
fn environment_from_env() -> Result<Environment> {
    match std::env::var("RF_ENV") {
        Ok(raw) => parse_environment(Some(raw)),
        Err(std::env::VarError::NotPresent) => parse_environment(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            anyhow::bail!("RF_ENV must be valid Unicode")
        }
    }
}

fn parse_environment(raw: Option<String>) -> Result<Environment> {
    match raw {
        Some(raw) => Environment::parse(&raw),
        None => Ok(Environment::Development),
    }
}

fn env_string(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Some(value),
        _ => None,
    }
}

fn trimmed_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Default number of days API request log rows are retained.
pub const DEFAULT_API_REQUEST_LOG_RETENTION_DAYS: i64 = 30;
/// Minimum configurable API request log retention.
pub const MIN_API_REQUEST_LOG_RETENTION_DAYS: i64 = 1;
/// Maximum configurable API request log retention.
pub const MAX_API_REQUEST_LOG_RETENTION_DAYS: i64 = 365;
/// Default bounded queue capacity between request middleware and writer.
pub const DEFAULT_API_REQUEST_LOG_QUEUE_CAPACITY: usize = 1024;
/// Minimum configurable request log queue capacity.
pub const MIN_API_REQUEST_LOG_QUEUE_CAPACITY: usize = 64;
/// Maximum configurable request log queue capacity.
pub const MAX_API_REQUEST_LOG_QUEUE_CAPACITY: usize = 16384;

/// Clamp request log retention to the supported range.
pub fn clamp_request_log_retention_days(days: i64) -> i64 {
    days.clamp(
        MIN_API_REQUEST_LOG_RETENTION_DAYS,
        MAX_API_REQUEST_LOG_RETENTION_DAYS,
    )
}

/// Clamp request log queue capacity to the supported range.
pub fn clamp_request_log_queue_capacity(capacity: i64) -> usize {
    capacity.clamp(
        MIN_API_REQUEST_LOG_QUEUE_CAPACITY as i64,
        MAX_API_REQUEST_LOG_QUEUE_CAPACITY as i64,
    ) as usize
}

/// Resolve API request log settings from raw environment values. Kept pure
/// for tests: the server calls it from `from_env`, which supplies `None` for
/// unset/blank variables.
pub(crate) fn parse_request_log_env(
    enabled_raw: Option<&str>,
    retention_raw: Option<&str>,
    capacity_raw: Option<&str>,
) -> Result<(bool, i64, usize)> {
    let enabled = match enabled_raw {
        Some(raw) => parse_env_bool("API_REQUEST_LOG_ENABLED", raw)?,
        None => true,
    };
    let retention = match retention_raw {
        Some(raw) => raw.trim().parse::<i64>().map_err(|error| {
            anyhow::anyhow!("API_REQUEST_LOG_RETENTION_DAYS is invalid ({raw:?}): {error}")
        })?,
        None => DEFAULT_API_REQUEST_LOG_RETENTION_DAYS,
    };
    let capacity = match capacity_raw {
        Some(raw) => raw.trim().parse::<i64>().map_err(|error| {
            anyhow::anyhow!("API_REQUEST_LOG_QUEUE_CAPACITY is invalid ({raw:?}): {error}")
        })?,
        None => DEFAULT_API_REQUEST_LOG_QUEUE_CAPACITY as i64,
    };
    Ok((
        enabled,
        clamp_request_log_retention_days(retention),
        clamp_request_log_queue_capacity(capacity),
    ))
}

/// Resolve Prometheus metrics settings from raw environment values.
/// `METRICS_ENABLED` defaults to `true`; an empty or whitespace-only
/// `METRICS_BEARER_TOKEN` is treated as unset (the endpoint returns 404).
pub(crate) fn parse_metrics_env(
    enabled_raw: Option<&str>,
    token_raw: Option<&str>,
) -> Result<(bool, Option<String>)> {
    let enabled = match enabled_raw {
        Some(raw) => parse_env_bool("METRICS_ENABLED", raw)?,
        None => true,
    };
    let token = token_raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Ok((enabled, token))
}

fn parse_env_bool(name: &str, raw: &str) -> Result<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => anyhow::bail!("{name} must be a boolean, got {other:?}"),
    }
}

/// Minimal VAPID public key shape check shared by the API config: base64url
/// without padding and at least 80 characters (a P-256 uncompressed point is
/// 65 bytes / 87 characters).
pub(crate) fn valid_vapid_public_key(value: &str) -> bool {
    let length = value.len();
    (80..=512).contains(&length)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// A VAPID private key is a raw 32-byte P-256 scalar encoded as unpadded
/// base64url (43 characters), matching `npx web-push generate-vapid-keys`.
pub(crate) fn valid_vapid_private_key(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn env_parse<T>(name: &str) -> Result<Option<T>>
where
    T: FromStr,
    T::Err: Display,
{
    match env_string(name) {
        Some(raw) => match raw.trim().parse() {
            Ok(value) => Ok(Some(value)),
            Err(error) => Err(anyhow::anyhow!("{name} is invalid ({raw:?}): {error}")),
        },
        None => Ok(None),
    }
}

fn env_bool(name: &str) -> Result<Option<bool>> {
    match env_string(name) {
        Some(raw) => parse_env_bool(name, &raw).map(Some),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_config_debug_redacts_connection_secrets() {
        let config = ApiConfig::for_test_with_redis("redis://:redis_secret@127.0.0.1:6379");

        // Compile-time drift guard: name every field so adding one to
        // `ApiConfig` forces a decision about whether `Debug` must show or
        // redact it. Do not replace these names with `..`.
        let ApiConfig {
            database_url: _,
            redis_url: _,
            bind: _,
            cookie_secure: _,
            session_ttl_days: _,
            login_max_attempts: _,
            login_window_secs: _,
            websdr_allow_private: _,
            environment: _,
            api_request_log_enabled: _,
            api_request_log_retention_days: _,
            api_request_log_queue_capacity: _,
            metrics_enabled: _,
            metrics_bearer_token: _,
            public_base_url: _,
            webpush_public_key: _,
            webpush_private_key: _,
            webpush_subject: _,
        } = &config;

        let debug = format!("{config:?}");

        // Never include `debug` in panic messages: that would print the secrets.
        assert!(
            debug.contains("<redacted>"),
            "Debug output must contain the redaction marker"
        );
        assert!(
            !debug.contains("rf_dev_password"),
            "Debug output must not contain the database password"
        );
        assert!(
            !debug.contains("postgres://"),
            "Debug output must not contain the database URL"
        );
        assert!(
            !debug.contains("redis_secret"),
            "Debug output must not contain the Redis password"
        );
        assert!(
            !debug.contains("redis://"),
            "Debug output must not contain the Redis URL"
        );

        // Non-secret fields stay visible.
        for field in [
            "bind",
            "cookie_secure",
            "session_ttl_days",
            "login_max_attempts",
            "login_window_secs",
            "websdr_allow_private",
            "environment",
            "api_request_log_enabled",
            "api_request_log_retention_days",
            "api_request_log_queue_capacity",
            "metrics_enabled",
        ] {
            assert!(
                debug.contains(field),
                "Debug output must show the non-secret {field} field"
            );
        }
        assert!(debug.contains("0.0.0.0:8080"));
    }

    #[test]
    fn api_request_log_config_parses_env_defaults_and_clamps() {
        assert_eq!(
            parse_request_log_env(None, None, None).expect("defaults"),
            (true, 30, 1024)
        );
        assert_eq!(
            parse_request_log_env(Some("false"), None, None).expect("disabled"),
            (false, 30, 1024)
        );
        assert_eq!(
            parse_request_log_env(Some("0"), Some("10"), Some("512")).expect("explicit"),
            (false, 10, 512)
        );

        for raw in ["1", "true", "TRUE", "yes", "on"] {
            assert!(
                parse_request_log_env(Some(raw), None, None)
                    .expect("true value")
                    .0
            );
        }
        for raw in ["0", "false", "FALSE", "no", "off"] {
            assert!(
                !parse_request_log_env(Some(raw), None, None)
                    .expect("false value")
                    .0
            );
        }

        for (raw, expected) in [
            ("0", 1),
            ("-5", 1),
            ("1", 1),
            ("30", 30),
            ("365", 365),
            ("500", 365),
        ] {
            assert_eq!(
                parse_request_log_env(None, Some(raw), None)
                    .expect("retention")
                    .1,
                expected
            );
        }
        for (raw, expected) in [
            ("0", 64),
            ("-5", 64),
            ("64", 64),
            ("1024", 1024),
            ("16384", 16384),
            ("999999", 16384),
        ] {
            assert_eq!(
                parse_request_log_env(None, None, Some(raw))
                    .expect("capacity")
                    .2,
                expected
            );
        }

        let invalid_bool =
            parse_request_log_env(Some("maybe"), None, None).expect_err("invalid boolean");
        assert!(invalid_bool.to_string().contains("API_REQUEST_LOG_ENABLED"));
        let invalid_days =
            parse_request_log_env(None, Some("abc"), None).expect_err("invalid retention");
        assert!(
            invalid_days
                .to_string()
                .contains("API_REQUEST_LOG_RETENTION_DAYS")
        );
        let invalid_capacity =
            parse_request_log_env(None, None, Some("abc")).expect_err("invalid capacity");
        assert!(
            invalid_capacity
                .to_string()
                .contains("API_REQUEST_LOG_QUEUE_CAPACITY")
        );
    }

    #[test]
    fn test_config_disables_request_log_and_keeps_safe_defaults() {
        let config = ApiConfig::for_test();
        assert!(!config.api_request_log_enabled);
        assert_eq!(config.api_request_log_retention_days, 30);
        assert_eq!(config.api_request_log_queue_capacity, 1024);
        assert!(!config.metrics_enabled);
        assert_eq!(config.metrics_bearer_token, None);
        assert!(!config.metrics_active());
        assert!(!format!("{config:?}").contains("rf_dev_password"));
    }

    #[test]
    fn metrics_config_parses_env_defaults_and_handles_empty_token() {
        assert_eq!(
            parse_metrics_env(None, None).expect("defaults"),
            (true, None)
        );
        assert_eq!(
            parse_metrics_env(Some("false"), Some("s3cret-token")).expect("explicit"),
            (false, Some("s3cret-token".to_string()))
        );
        assert_eq!(
            parse_metrics_env(Some("0"), Some("   ")).expect("blank token"),
            (false, None)
        );
        assert_eq!(
            parse_metrics_env(None, Some("  padded-token \n")).expect("trimmed token"),
            (true, Some("padded-token".to_string()))
        );
        for raw in ["1", "true", "TRUE", "yes", "on"] {
            assert!(
                parse_metrics_env(Some(raw), None).expect("true value").0,
                "{raw} must enable metrics"
            );
        }
        for raw in ["0", "false", "FALSE", "no", "off"] {
            assert!(
                !parse_metrics_env(Some(raw), None).expect("false value").0,
                "{raw} must disable metrics"
            );
        }
        let error = parse_metrics_env(Some("maybe"), None).expect_err("invalid boolean");
        assert!(error.to_string().contains("METRICS_ENABLED"));

        let mut config = ApiConfig::for_test();
        config.metrics_enabled = true;
        assert!(!config.metrics_active(), "no token disables the endpoint");
        assert_eq!(config.metrics_token(), None);
        config.metrics_bearer_token = Some("  ".to_string());
        assert!(
            !config.metrics_active(),
            "blank token disables the endpoint"
        );
        assert_eq!(config.metrics_token(), None);
        config.metrics_bearer_token = Some("  token  ".to_string());
        assert!(config.metrics_active());
        assert_eq!(config.metrics_token(), Some("token"));
        config.metrics_enabled = false;
        assert!(!config.metrics_active(), "disabled flag wins");
        assert_eq!(config.metrics_token(), None);
    }

    #[test]
    fn api_config_debug_redacts_metrics_bearer_token() {
        let token = "METRICS_SUPERSECRET_TOKEN_VALUE";
        let config = ApiConfig {
            metrics_enabled: true,
            metrics_bearer_token: Some(token.to_string()),
            ..ApiConfig::for_test()
        };
        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(debug.contains("metrics_enabled"));
        assert!(
            !debug.contains(token),
            "Debug must not expose the metrics token"
        );
        assert!(!debug.contains("SUPERSECRET"));
    }

    #[test]
    fn api_config_debug_redacts_webpush_private_key() {
        let public = "B".repeat(87);
        let private = format!("SUPERSECRET{}", "A".repeat(32));
        assert_eq!(private.len(), 43);
        let config = ApiConfig {
            webpush_public_key: Some(public.clone()),
            webpush_private_key: Some(private.clone()),
            webpush_subject: Some("mailto:admin@example.test".to_string()),
            ..ApiConfig::for_test()
        };

        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(
            !debug.contains(&private),
            "Debug must not expose the VAPID private key"
        );
        assert!(
            !format!("{:?}", config).contains("SUPERSECRET"),
            "Debug must not expose any part of the private key"
        );
        assert!(config.webpush_enabled());
    }

    #[test]
    fn webpush_requires_valid_complete_public_and_private_keys() {
        let valid_public = "B".repeat(87);
        let valid_private = "P".repeat(43);
        let short_public = "B".repeat(79);
        let invalid_chars = format!("{}=", "B".repeat(86));

        let mut config = ApiConfig::for_test();
        assert!(!config.webpush_enabled(), "unset keys disable WebPush");

        config.webpush_public_key = Some(valid_public.clone());
        assert!(
            !config.webpush_enabled(),
            "a public key alone is incomplete"
        );

        config.webpush_public_key = None;
        config.webpush_private_key = Some(valid_private.clone());
        assert!(
            !config.webpush_enabled(),
            "a private key alone is incomplete"
        );

        config.webpush_public_key = Some(short_public);
        config.webpush_private_key = Some(valid_private.clone());
        assert!(
            !config.webpush_enabled(),
            "a short public key must disable WebPush"
        );

        for invalid in [
            invalid_chars,
            format!("{} {}", "B".repeat(43), "B".repeat(43)),
            "not+base64/url".to_string() + &"A".repeat(80),
        ] {
            config.webpush_public_key = Some(invalid);
            assert!(
                !config.webpush_enabled(),
                "invalid base64url public keys must disable WebPush"
            );
        }

        config.webpush_public_key = Some(valid_public.clone());
        for invalid_private in [
            String::new(),
            "short".to_string(),
            "P".repeat(42),
            "P".repeat(44),
            format!("{}=", "P".repeat(42)),
            format!("{} {}", "P".repeat(21), "P".repeat(21)),
        ] {
            config.webpush_private_key = Some(invalid_private);
            assert!(
                !config.webpush_enabled(),
                "invalid private keys must disable WebPush"
            );
        }

        config.webpush_public_key = Some(valid_public);
        config.webpush_private_key = Some(valid_private);
        assert!(config.webpush_enabled());
    }

    fn production_config() -> ApiConfig {
        ApiConfig {
            environment: Environment::Production,
            cookie_secure: true,
            ..ApiConfig::for_test()
        }
    }

    #[test]
    fn production_requires_secure_cookies() {
        let mut config = production_config();
        config.cookie_secure = false;

        let error = config
            .validate_for_environment()
            .expect_err("production must reject insecure cookies");
        assert!(
            error.to_string().contains("COOKIE_SECURE"),
            "error must name COOKIE_SECURE: {error}"
        );

        config.cookie_secure = true;
        config
            .validate_for_environment()
            .expect("production with secure cookies is valid");
    }

    #[test]
    fn production_rejects_private_websdr() {
        let mut config = production_config();
        config.websdr_allow_private = true;

        let error = config
            .validate_for_environment()
            .expect_err("production must reject private WebSDR access");
        assert!(
            error.to_string().contains("WEBSDR_ALLOW_PRIVATE"),
            "error must name WEBSDR_ALLOW_PRIVATE: {error}"
        );
    }

    #[test]
    fn production_rejects_invalid_ttl_and_limits() {
        let base = production_config();

        for ttl in [0, -1, 366] {
            let config = ApiConfig {
                session_ttl_days: ttl,
                ..base.clone()
            };
            let error = config
                .validate_for_environment()
                .expect_err("invalid session TTL must be rejected");
            assert!(
                error.to_string().contains("SESSION_TTL_DAYS"),
                "error must name SESSION_TTL_DAYS: {error}"
            );
        }
        for ttl in [1, 365] {
            let config = ApiConfig {
                session_ttl_days: ttl,
                ..base.clone()
            };
            config
                .validate_for_environment()
                .expect("boundary session TTL is valid");
        }

        for attempts in [0, 101] {
            let config = ApiConfig {
                login_max_attempts: attempts,
                ..base.clone()
            };
            let error = config
                .validate_for_environment()
                .expect_err("invalid login attempt limit must be rejected");
            assert!(
                error.to_string().contains("LOGIN_MAX_ATTEMPTS"),
                "error must name LOGIN_MAX_ATTEMPTS: {error}"
            );
        }
        for attempts in [1, 100] {
            let config = ApiConfig {
                login_max_attempts: attempts,
                ..base.clone()
            };
            config
                .validate_for_environment()
                .expect("boundary login attempt limit is valid");
        }

        for window in [59, 86401] {
            let config = ApiConfig {
                login_window_secs: window,
                ..base.clone()
            };
            let error = config
                .validate_for_environment()
                .expect_err("invalid login window must be rejected");
            assert!(
                error.to_string().contains("LOGIN_WINDOW_SECS"),
                "error must name LOGIN_WINDOW_SECS: {error}"
            );
        }
        for window in [60, 86400] {
            let config = ApiConfig {
                login_window_secs: window,
                ..base.clone()
            };
            config
                .validate_for_environment()
                .expect("boundary login window is valid");
        }
    }

    #[test]
    fn unknown_environment_is_rejected() {
        assert_eq!(
            Environment::parse("Production").expect("case-insensitive production"),
            Environment::Production
        );
        assert_eq!(
            Environment::parse("DEVELOPMENT").expect("case-insensitive development"),
            Environment::Development
        );

        for raw in ["", "staging", "prod", "production2"] {
            Environment::parse(raw).expect_err("unknown environment must be rejected");
        }
    }

    #[test]
    fn absent_environment_defaults_to_development() {
        assert_eq!(
            parse_environment(None).expect("an unset RF_ENV uses development"),
            Environment::Development
        );
    }

    #[test]
    fn explicitly_empty_environment_is_invalid() {
        for raw in ["", " ", "\t", "\n"] {
            let error = parse_environment(Some(raw.to_string()))
                .expect_err("an explicitly present but empty RF_ENV must be rejected");
            assert!(
                error.to_string().contains("RF_ENV"),
                "the error must name RF_ENV for {raw:?}: {error}"
            );
        }
    }

    #[test]
    fn development_allows_insecure_cookies() {
        let config = ApiConfig {
            environment: Environment::Development,
            cookie_secure: false,
            websdr_allow_private: true,
            ..ApiConfig::for_test()
        };

        config
            .validate_for_environment()
            .expect("development keeps allowing local insecure values");
    }
}
