//! Watchdog process configuration read from the environment.
//!
//! [`Config::from_lookup`] accepts an arbitrary lookup function so tests can
//! build configuration without mutating the process environment. A missing
//! `DATABASE_URL` is only rejected by [`Config::from_env`], which keeps the
//! lookup-based constructor usable for default and parser tests.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;
use std::time::Duration;

use anyhow::bail;
use core_models::enums::SourceType;

/// Default `API_BASE_URL`.
pub const DEFAULT_API_BASE_URL: &str = "http://api:8080";
/// Default `PUBLIC_BASE_URL` used to build alert deep links.
pub const DEFAULT_PUBLIC_BASE_URL: &str = "http://localhost:5173";
/// Default `WATCHDOG_POLL_SECS`.
pub const DEFAULT_POLL_SECS: u64 = 60;
/// Default `WATCHDOG_DISPATCH_SECS`.
pub const DEFAULT_DISPATCH_SECS: u64 = 10;
/// Default `WATCHDOG_HEALTH_SECS`.
pub const DEFAULT_HEALTH_SECS: u64 = 60;
/// Default `WATCHDOG_MAX_ATTEMPTS`.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 5;
/// Default `WATCHDOG_INGEST_STALE_SECS` (35 days).
pub const DEFAULT_INGEST_STALE_SECS: u64 = 3_024_000;
/// Default `WATCHDOG_INGEST_RUNNING_MAX_SECS` (24 hours).
pub const DEFAULT_INGEST_RUNNING_MAX_SECS: u64 = 86_400;
/// Default `WATCHDOG_INGEST_SOURCES`, in `Source::as_str()` terms.
pub const DEFAULT_INGEST_SOURCES: &str =
    "RRL,RADIOLINK,PWP,BROADCAST_RADIO,BROADCAST_TV,AMATEUR,GSM,AIRPORT,REGISTRY,PKP";

/// Runtime configuration for the matcher, dispatcher, and health loops.
#[derive(Clone)]
pub struct Config {
    /// PostgreSQL connection string (`DATABASE_URL`, required at runtime).
    pub database_url: String,
    /// Base URL of the API (`API_BASE_URL`).
    pub api_base_url: String,
    /// Public frontend origin used in deep links (`PUBLIC_BASE_URL`).
    pub public_base_url: String,
    /// Telegram bot token (`TELEGRAM_BOT_TOKEN`, secret).
    pub telegram_bot_token: Option<String>,
    /// Admin Discord webhook (`WATCHDOG_ADMIN_DISCORD_WEBHOOK`, secret).
    pub admin_discord_webhook: Option<String>,
    /// Admin Telegram chat id (`WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`).
    pub admin_telegram_chat_id: Option<String>,
    /// Matcher poll interval (`WATCHDOG_POLL_SECS`).
    pub poll_interval: Duration,
    /// Dispatcher poll interval (`WATCHDOG_DISPATCH_SECS`).
    pub dispatch_interval: Duration,
    /// Health-check interval (`WATCHDOG_HEALTH_SECS`).
    pub health_interval: Duration,
    /// Delivery retries before an alert is marked failed (`WATCHDOG_MAX_ATTEMPTS`).
    pub max_attempts: u32,
    /// Maximum age of the newest successful ingest run
    /// (`WATCHDOG_INGEST_STALE_SECS`).
    pub ingest_stale_after: Duration,
    /// Maximum time a `RUNNING` ingest is treated as in progress
    /// (`WATCHDOG_INGEST_RUNNING_MAX_SECS`).
    pub ingest_running_max: Duration,
    /// Ingest sources monitored for staleness (`WATCHDOG_INGEST_SOURCES`).
    pub ingest_sources: Vec<String>,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("api_base_url", &self.api_base_url)
            .field("public_base_url", &self.public_base_url)
            .field("telegram_bot_token", &self.telegram_bot_token.is_some())
            .field(
                "admin_discord_webhook",
                &self.admin_discord_webhook.is_some(),
            )
            .field(
                "admin_telegram_chat_id",
                &self.admin_telegram_chat_id.is_some(),
            )
            .field("poll_interval", &self.poll_interval)
            .field("dispatch_interval", &self.dispatch_interval)
            .field("health_interval", &self.health_interval)
            .field("max_attempts", &self.max_attempts)
            .field("ingest_stale_after", &self.ingest_stale_after)
            .field("ingest_running_max", &self.ingest_running_max)
            .field("ingest_sources", &self.ingest_sources)
            .finish()
    }
}

impl Config {
    /// Build a configuration from the process environment.
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())?.validate_runtime()
    }

    /// Enforce values that are required to run the bot but not to parse it.
    fn validate_runtime(self) -> anyhow::Result<Self> {
        if self.database_url.is_empty() {
            bail!("DATABASE_URL must be set");
        }
        Ok(self)
    }

    /// Whether alert deep links still point at the localhost development UI.
    pub fn uses_default_public_base_url(&self) -> bool {
        self.public_base_url.trim_end_matches('/') == DEFAULT_PUBLIC_BASE_URL
    }

    /// Build a configuration from a caller-provided lookup function.
    ///
    /// `lookup` is called once per known key and may return `None` when the
    /// key is unset. Missing optional keys fall back to their defaults.
    pub fn from_lookup<F>(lookup: F) -> anyhow::Result<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        let database_url = non_empty(lookup("DATABASE_URL")).unwrap_or_default();
        let api_base_url =
            non_empty(lookup("API_BASE_URL")).unwrap_or_else(|| DEFAULT_API_BASE_URL.to_string());
        let public_base_url = non_empty(lookup("PUBLIC_BASE_URL"))
            .unwrap_or_else(|| DEFAULT_PUBLIC_BASE_URL.to_string());
        let telegram_bot_token = non_empty(lookup("TELEGRAM_BOT_TOKEN"));
        let admin_discord_webhook = non_empty(lookup("WATCHDOG_ADMIN_DISCORD_WEBHOOK"));
        let admin_telegram_chat_id = non_empty(lookup("WATCHDOG_ADMIN_TELEGRAM_CHAT_ID"));
        let poll_interval = parse_duration(
            lookup("WATCHDOG_POLL_SECS"),
            "WATCHDOG_POLL_SECS",
            DEFAULT_POLL_SECS,
        )?;
        let dispatch_interval = parse_duration(
            lookup("WATCHDOG_DISPATCH_SECS"),
            "WATCHDOG_DISPATCH_SECS",
            DEFAULT_DISPATCH_SECS,
        )?;
        let health_interval = parse_duration(
            lookup("WATCHDOG_HEALTH_SECS"),
            "WATCHDOG_HEALTH_SECS",
            DEFAULT_HEALTH_SECS,
        )?;
        let max_attempts =
            parse_env::<u32>(lookup("WATCHDOG_MAX_ATTEMPTS"), "WATCHDOG_MAX_ATTEMPTS")?
                .unwrap_or(DEFAULT_MAX_ATTEMPTS);
        if max_attempts == 0 {
            bail!("WATCHDOG_MAX_ATTEMPTS must be at least 1");
        }
        let ingest_stale_after = parse_duration(
            lookup("WATCHDOG_INGEST_STALE_SECS"),
            "WATCHDOG_INGEST_STALE_SECS",
            DEFAULT_INGEST_STALE_SECS,
        )?;
        let ingest_running_max = parse_duration(
            lookup("WATCHDOG_INGEST_RUNNING_MAX_SECS"),
            "WATCHDOG_INGEST_RUNNING_MAX_SECS",
            DEFAULT_INGEST_RUNNING_MAX_SECS,
        )?;
        let ingest_sources = parse_sources(lookup("WATCHDOG_INGEST_SOURCES"))?;

        Ok(Self {
            database_url,
            api_base_url,
            public_base_url,
            telegram_bot_token,
            admin_discord_webhook,
            admin_telegram_chat_id,
            poll_interval,
            dispatch_interval,
            health_interval,
            max_attempts,
            ingest_stale_after,
            ingest_running_max,
            ingest_sources,
        })
    }
}

fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_env<T>(raw: Option<String>, key: &str) -> anyhow::Result<Option<T>>
where
    T: FromStr,
    T::Err: Display,
{
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse()
        .map(Some)
        .map_err(|error| anyhow::anyhow!("{key} has invalid value {raw:?}: {error}"))
}

fn parse_duration(raw: Option<String>, key: &str, default_secs: u64) -> anyhow::Result<Duration> {
    let secs = parse_env::<u64>(raw, key)?.unwrap_or(default_secs);
    if secs == 0 {
        bail!("{key} must be at least 1 second");
    }
    Ok(Duration::from_secs(secs))
}

/// Parse a comma-separated source list and normalize it to `Source::as_str()`.
///
/// Rejecting unknown names avoids silently monitoring a typo that would then
/// look permanently missing. Duplicates are dropped, keeping the first order.
fn parse_sources(raw: Option<String>) -> anyhow::Result<Vec<String>> {
    let raw = non_empty(raw).unwrap_or_else(|| DEFAULT_INGEST_SOURCES.to_string());
    let mut sources: Vec<String> = Vec::new();
    for entry in raw.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            bail!("WATCHDOG_INGEST_SOURCES must not contain an empty source");
        }
        let source: SourceType = entry
            .parse()
            .map_err(|_| anyhow::anyhow!("WATCHDOG_INGEST_SOURCES has unknown source {entry:?}"))?;
        if matches!(source, SourceType::Community | SourceType::Manual) {
            bail!("WATCHDOG_INGEST_SOURCES has unsupported source {entry:?}");
        }
        let name = source.as_str().to_string();
        if !sources.contains(&name) {
            sources.push(name);
        }
    }
    if sources.is_empty() {
        bail!("WATCHDOG_INGEST_SOURCES must list at least one source");
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup_from<'a>(entries: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            entries
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn applies_documented_defaults() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert!(config.database_url.is_empty());
        assert_eq!(config.api_base_url, "http://api:8080");
        assert_eq!(config.public_base_url, DEFAULT_PUBLIC_BASE_URL);
        assert!(config.telegram_bot_token.is_none());
        assert!(config.admin_discord_webhook.is_none());
        assert!(config.admin_telegram_chat_id.is_none());
        assert_eq!(config.poll_interval, Duration::from_secs(60));
        assert_eq!(config.dispatch_interval, Duration::from_secs(10));
        assert_eq!(config.health_interval, Duration::from_secs(60));
        assert_eq!(config.max_attempts, 5);
        assert_eq!(
            config.ingest_stale_after,
            Duration::from_secs(DEFAULT_INGEST_STALE_SECS)
        );
        assert_eq!(
            config.ingest_running_max,
            Duration::from_secs(DEFAULT_INGEST_RUNNING_MAX_SECS)
        );
        assert_eq!(
            config.ingest_sources,
            [
                "RRL",
                "RADIOLINK",
                "PWP",
                "BROADCAST_RADIO",
                "BROADCAST_TV",
                "AMATEUR",
                "GSM",
                "AIRPORT",
                "REGISTRY",
                "PKP",
            ]
        );
    }

    #[test]
    fn reads_overrides() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://example/db"),
            ("API_BASE_URL", "http://api.internal:9000"),
            ("PUBLIC_BASE_URL", "https://rf.example"),
            ("TELEGRAM_BOT_TOKEN", "token"),
            (
                "WATCHDOG_ADMIN_DISCORD_WEBHOOK",
                "https://discord.com/api/webhooks/1/x",
            ),
            ("WATCHDOG_ADMIN_TELEGRAM_CHAT_ID", "-100123"),
            ("WATCHDOG_POLL_SECS", "30"),
            ("WATCHDOG_DISPATCH_SECS", "5"),
            ("WATCHDOG_HEALTH_SECS", "120"),
            ("WATCHDOG_MAX_ATTEMPTS", "3"),
            ("WATCHDOG_INGEST_STALE_SECS", "3600"),
            ("WATCHDOG_INGEST_RUNNING_MAX_SECS", "1800"),
            ("WATCHDOG_INGEST_SOURCES", "rrl, broadcast_tv ,PWP,RRL"),
        ]))
        .expect("overrides");

        assert_eq!(config.database_url, "postgres://example/db");
        assert_eq!(config.api_base_url, "http://api.internal:9000");
        assert_eq!(config.public_base_url, "https://rf.example");
        assert_eq!(config.telegram_bot_token.as_deref(), Some("token"));
        assert_eq!(
            config.admin_discord_webhook.as_deref(),
            Some("https://discord.com/api/webhooks/1/x")
        );
        assert_eq!(config.admin_telegram_chat_id.as_deref(), Some("-100123"));
        assert_eq!(config.poll_interval, Duration::from_secs(30));
        assert_eq!(config.dispatch_interval, Duration::from_secs(5));
        assert_eq!(config.health_interval, Duration::from_secs(120));
        assert_eq!(config.max_attempts, 3);
        assert_eq!(config.ingest_stale_after, Duration::from_secs(3600));
        assert_eq!(config.ingest_running_max, Duration::from_secs(1800));
        assert_eq!(config.ingest_sources, ["RRL", "BROADCAST_TV", "PWP"]);
    }

    #[test]
    fn blank_values_fall_back_to_defaults() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "  "),
            ("API_BASE_URL", ""),
            ("PUBLIC_BASE_URL", " "),
            ("TELEGRAM_BOT_TOKEN", ""),
            ("WATCHDOG_POLL_SECS", " "),
            ("WATCHDOG_MAX_ATTEMPTS", ""),
        ]))
        .expect("blank values");

        assert!(config.database_url.is_empty());
        assert_eq!(config.api_base_url, DEFAULT_API_BASE_URL);
        assert_eq!(config.public_base_url, DEFAULT_PUBLIC_BASE_URL);
        assert!(config.telegram_bot_token.is_none());
        assert_eq!(config.poll_interval, Duration::from_secs(60));
        assert_eq!(config.max_attempts, DEFAULT_MAX_ATTEMPTS);
    }

    #[test]
    fn rejects_invalid_numbers_and_zero_intervals() {
        for (key, value) in [
            ("WATCHDOG_POLL_SECS", "soon"),
            ("WATCHDOG_DISPATCH_SECS", "0"),
            ("WATCHDOG_HEALTH_SECS", "-1"),
            ("WATCHDOG_MAX_ATTEMPTS", "0"),
            ("WATCHDOG_MAX_ATTEMPTS", "many"),
            ("WATCHDOG_INGEST_STALE_SECS", "0"),
            ("WATCHDOG_INGEST_STALE_SECS", "soon"),
            ("WATCHDOG_INGEST_RUNNING_MAX_SECS", "0"),
            ("WATCHDOG_INGEST_RUNNING_MAX_SECS", "soon"),
        ] {
            let error = Config::from_lookup(lookup_from(&[(key, value)]))
                .expect_err("invalid value must be rejected");
            assert!(
                error.to_string().contains(key),
                "{key}={value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn rejects_unknown_empty_or_unsupported_ingest_sources() {
        for value in ["RRL,NOPE", "RRL,,PWP", ",", "COMMUNITY", "RRL,MANUAL"] {
            let error = Config::from_lookup(lookup_from(&[("WATCHDOG_INGEST_SOURCES", value)]))
                .expect_err("invalid ingest sources must be rejected");
            assert!(
                error.to_string().contains("WATCHDOG_INGEST_SOURCES"),
                "{value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn blank_ingest_settings_fall_back_to_defaults() {
        let config = Config::from_lookup(lookup_from(&[
            ("WATCHDOG_INGEST_STALE_SECS", " "),
            ("WATCHDOG_INGEST_RUNNING_MAX_SECS", " "),
            ("WATCHDOG_INGEST_SOURCES", ""),
        ]))
        .expect("blank ingest settings");

        assert_eq!(
            config.ingest_stale_after,
            Duration::from_secs(DEFAULT_INGEST_STALE_SECS)
        );
        assert_eq!(
            config.ingest_running_max,
            Duration::from_secs(DEFAULT_INGEST_RUNNING_MAX_SECS)
        );
        assert_eq!(config.ingest_sources.len(), 10);
    }

    #[test]
    fn from_lookup_allows_an_empty_database_url_for_parser_tests() {
        // `from_lookup` deliberately allows an empty URL for parser tests;
        // only the runtime validation used by `from_env` enforces the
        // requirement.
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert!(config.database_url.is_empty());
    }

    #[test]
    fn runtime_validation_requires_database_url() {
        let error = Config::from_lookup(|_| None)
            .expect("defaults")
            .validate_runtime()
            .expect_err("an empty DATABASE_URL must be rejected at runtime");
        assert!(error.to_string().contains("DATABASE_URL"));
    }

    #[test]
    fn detects_the_localhost_public_base_url() {
        let default = Config::from_lookup(|_| None).expect("defaults");
        assert!(default.uses_default_public_base_url());

        let trailing_slash = Config::from_lookup(lookup_from(&[(
            "PUBLIC_BASE_URL",
            "http://localhost:5173/",
        )]))
        .expect("trailing slash");
        assert!(trailing_slash.uses_default_public_base_url());

        let production =
            Config::from_lookup(lookup_from(&[("PUBLIC_BASE_URL", "https://rf.example")]))
                .expect("production");
        assert!(!production.uses_default_public_base_url());
    }

    #[test]
    fn debug_redacts_secrets() {
        let config = Config::from_lookup(lookup_from(&[
            (
                "DATABASE_URL",
                "postgres://db-user:db-password@localhost/rf",
            ),
            ("TELEGRAM_BOT_TOKEN", "secret-token"),
            (
                "WATCHDOG_ADMIN_DISCORD_WEBHOOK",
                "https://discord.com/api/webhooks/1/secret-webhook",
            ),
        ]))
        .expect("config");

        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("db-password"));
        assert!(!debug.contains("secret-token"));
        assert!(!debug.contains("secret-webhook"));
    }
}
