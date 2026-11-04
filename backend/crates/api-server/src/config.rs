use std::fmt::Display;
use std::net::SocketAddr;
use std::str::FromStr;

use anyhow::{Context, Result};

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

        Ok(Self {
            database_url,
            redis_url,
            bind,
            cookie_secure: env_bool("COOKIE_SECURE")?.unwrap_or(false),
            session_ttl_days: env_parse("SESSION_TTL_DAYS")?.unwrap_or(30),
            login_max_attempts: env_parse("LOGIN_MAX_ATTEMPTS")?.unwrap_or(5),
            login_window_secs: env_parse("LOGIN_WINDOW_SECS")?.unwrap_or(900),
            websdr_allow_private: env_bool("WEBSDR_ALLOW_PRIVATE")?.unwrap_or(false),
        })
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

fn env_string(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Some(value),
        _ => None,
    }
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
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(Some(true)),
            "0" | "false" | "no" | "off" => Ok(Some(false)),
            other => anyhow::bail!("{name} must be a boolean, got {other:?}"),
        },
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
        ] {
            assert!(
                debug.contains(field),
                "Debug output must show the non-secret {field} field"
            );
        }
        assert!(debug.contains("0.0.0.0:8080"));
    }
}
