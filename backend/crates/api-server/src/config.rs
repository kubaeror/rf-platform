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
            public_base_url: env_string("PUBLIC_BASE_URL")
                .map(|value| value.trim().trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty()),
            webpush_public_key: trimmed_env("WEBPUSH_VAPID_PUBLIC_KEY"),
            webpush_private_key: trimmed_env("WEBPUSH_VAPID_PRIVATE_KEY"),
            webpush_subject: trimmed_env("WEBPUSH_SUBJECT"),
        };
        config.validate_for_environment()?;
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
            environment: _,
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
        ] {
            assert!(
                debug.contains(field),
                "Debug output must show the non-secret {field} field"
            );
        }
        assert!(debug.contains("0.0.0.0:8080"));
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
