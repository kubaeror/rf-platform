//! Watchdog process configuration read from the environment.
//!
//! [`Config::from_lookup`] accepts an arbitrary lookup function so tests can
//! build configuration without mutating the process environment. A missing
//! `DATABASE_URL` is only rejected by [`Config::from_env`], which keeps the
//! lookup-based constructor usable for default and parser tests.

use std::fmt::{self, Display, Formatter};
use std::net::IpAddr;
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
/// Default `PASS_REMINDER_INTERVAL_SECS`.
pub const DEFAULT_PASS_REMINDER_INTERVAL_SECS: u64 = 300;
/// Minimum `PASS_REMINDER_INTERVAL_SECS`.
pub const MIN_PASS_REMINDER_INTERVAL_SECS: u64 = 60;
/// Default `WATCHDOG_MAX_ATTEMPTS`.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 5;
/// Default `WATCHDOG_INGEST_STALE_SECS` (35 days).
pub const DEFAULT_INGEST_STALE_SECS: u64 = 3_024_000;
/// Default `WATCHDOG_INGEST_RUNNING_MAX_SECS` (24 hours).
pub const DEFAULT_INGEST_RUNNING_MAX_SECS: u64 = 86_400;
/// Default `WATCHDOG_INGEST_SOURCES`, in `Source::as_str()` terms.
pub const DEFAULT_INGEST_SOURCES: &str =
    "RRL,RADIOLINK,PWP,BROADCAST_RADIO,BROADCAST_TV,AMATEUR,GSM,AIRPORT,REGISTRY,PKP";

/// Deployment environment selected by `RF_ENV`.
///
/// Production turns the public deep-link origin into a fail-closed setting: a
/// localhost default or a non-HTTPS URL stops the watchdog at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    /// Parse `RF_ENV`. The value is case-insensitive; anything other than
    /// `development` or `production` is a startup error.
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            other => anyhow::bail!("RF_ENV must be development or production, got {other:?}"),
        }
    }

    /// Whether production-only validation applies.
    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

/// Runtime configuration for the matcher, dispatcher, and health loops.
#[derive(Clone)]
pub struct Config {
    /// PostgreSQL connection string (`DATABASE_URL`, required at runtime).
    pub database_url: String,
    /// Base URL of the API (`API_BASE_URL`).
    pub api_base_url: String,
    /// Public frontend origin used in deep links (`PUBLIC_BASE_URL`).
    pub public_base_url: String,
    /// Deployment environment (`RF_ENV`).
    pub environment: Environment,
    /// Optional external dead-man switch pinged after every health pass
    /// (`WATCHDOG_HEALTHCHECK_URL`).
    pub healthcheck_url: Option<String>,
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
    /// Satellite pass reminder interval (`PASS_REMINDER_INTERVAL_SECS`). This
    /// is also the minimum pass-selection lookahead per tick, so short/zero
    /// `satellite_notify_before_min` watchdogs remind on the run before AOS.
    pub pass_reminder_interval: Duration,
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
    /// WebPush VAPID public key (`WEBPUSH_VAPID_PUBLIC_KEY`).
    pub webpush_vapid_public_key: Option<String>,
    /// WebPush VAPID private key (`WEBPUSH_VAPID_PRIVATE_KEY`, secret).
    pub webpush_vapid_private_key: Option<String>,
    /// WebPush VAPID subject (`WEBPUSH_SUBJECT`, usually `mailto:...`).
    pub webpush_subject: Option<String>,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("api_base_url", &self.api_base_url)
            .field("public_base_url", &self.public_base_url)
            .field("environment", &self.environment)
            // The healthcheck URL may embed a monitor token, so only its
            // presence is shown.
            .field("healthcheck_url", &self.healthcheck_url.is_some())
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
            .field("pass_reminder_interval", &self.pass_reminder_interval)
            .field("max_attempts", &self.max_attempts)
            .field("ingest_stale_after", &self.ingest_stale_after)
            .field("ingest_running_max", &self.ingest_running_max)
            .field("ingest_sources", &self.ingest_sources)
            .field("webpush_vapid_public_key", &self.webpush_vapid_public_key)
            .field(
                "webpush_vapid_private_key",
                &self
                    .webpush_vapid_private_key
                    .as_ref()
                    .map(|_| "<redacted>"),
            )
            .field("webpush_subject", &self.webpush_subject)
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

    /// Whether WebPush delivery is configured and ready to sign requests.
    /// Requires both VAPID keys and a plausible base64url public key
    /// (>= 80 characters); incomplete or malformed configuration disables
    /// WebPush without failing startup.
    pub fn webpush_enabled(&self) -> bool {
        let Some(public_key) = self
            .webpush_vapid_public_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return false;
        };
        let Some(private_key) = self
            .webpush_vapid_private_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return false;
        };
        valid_vapid_public_key(public_key) && valid_vapid_private_key(private_key)
    }

    /// Whether alert deep links still point at the localhost development UI.
    pub fn uses_default_public_base_url(&self) -> bool {
        let default = url::Url::parse(DEFAULT_PUBLIC_BASE_URL).expect("default URL is valid");
        match url::Url::parse(&self.public_base_url) {
            Ok(actual) => actual == default,
            Err(_) => self.public_base_url.trim_end_matches('/') == DEFAULT_PUBLIC_BASE_URL,
        }
    }

    /// Reject settings that are unsafe for the selected environment.
    ///
    /// A production watchdog that keeps the localhost default would send
    /// unusable deep links, and a plain-HTTP origin would leak alert links
    /// over the network. Local, loopback, and private hosts are rejected too,
    /// including explicitly empty values. All of them fail startup instead of
    /// warning.
    pub fn validate_for_environment(&self) -> anyhow::Result<()> {
        if self.environment.is_production() {
            let parsed = url::Url::parse(&self.public_base_url).map_err(|error| {
                anyhow::anyhow!(
                    "PUBLIC_BASE_URL must be a valid absolute URL when RF_ENV=production: {error}"
                )
            })?;

            if parsed.scheme() != "https" {
                anyhow::bail!("PUBLIC_BASE_URL must be an https:// origin when RF_ENV=production");
            }

            let Some(host) = parsed.host_str() else {
                anyhow::bail!("PUBLIC_BASE_URL must include a host when RF_ENV=production");
            };
            if is_local_or_private_host(host) {
                anyhow::bail!(
                    "PUBLIC_BASE_URL must not point at a localhost, loopback, or private host when RF_ENV=production"
                );
            }
        }
        Ok(())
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
        let public_base_url = normalize_public_base_url(
            &non_empty(lookup("PUBLIC_BASE_URL"))
                .unwrap_or_else(|| DEFAULT_PUBLIC_BASE_URL.to_string()),
        );
        // An explicitly present but empty `RF_ENV=` is invalid. Only an
        // absent variable selects the development default.
        let environment = match lookup("RF_ENV") {
            Some(raw) => Environment::parse(&raw)?,
            None => Environment::Development,
        };
        let healthcheck_url = non_empty(lookup("WATCHDOG_HEALTHCHECK_URL"));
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
        let pass_reminder_interval = parse_duration(
            lookup("PASS_REMINDER_INTERVAL_SECS"),
            "PASS_REMINDER_INTERVAL_SECS",
            DEFAULT_PASS_REMINDER_INTERVAL_SECS,
        )?;
        if pass_reminder_interval < Duration::from_secs(MIN_PASS_REMINDER_INTERVAL_SECS) {
            bail!(
                "PASS_REMINDER_INTERVAL_SECS must be at least {MIN_PASS_REMINDER_INTERVAL_SECS} seconds"
            );
        }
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
        let webpush_vapid_public_key = non_empty(lookup("WEBPUSH_VAPID_PUBLIC_KEY"));
        let webpush_vapid_private_key = non_empty(lookup("WEBPUSH_VAPID_PRIVATE_KEY"));
        let webpush_subject = non_empty(lookup("WEBPUSH_SUBJECT"));

        let config = Self {
            database_url,
            api_base_url,
            public_base_url,
            environment,
            healthcheck_url,
            telegram_bot_token,
            admin_discord_webhook,
            admin_telegram_chat_id,
            poll_interval,
            dispatch_interval,
            health_interval,
            pass_reminder_interval,
            max_attempts,
            ingest_stale_after,
            ingest_running_max,
            ingest_sources,
            webpush_vapid_public_key,
            webpush_vapid_private_key,
            webpush_subject,
        };
        config.validate_for_environment()?;
        if (config.webpush_vapid_public_key.is_some() || config.webpush_vapid_private_key.is_some())
            && !config.webpush_enabled()
        {
            tracing::warn!(
                "WebPush VAPID configuration is incomplete or invalid; WebPush delivery is disabled"
            );
        }
        Ok(config)
    }
}

/// Minimal base64url public key shape check matching the API configuration.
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

fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Lowercase the URL scheme without otherwise rewriting the origin.
///
/// `Url::parse` is case-insensitive about schemes, but keeping the configured
/// spelling would make deep links inconsistent (`HTTPS://host` vs
/// `https://host`). Only the scheme prefix is normalized so paths and ports
/// stay exactly as configured.
fn normalize_public_base_url(raw: &str) -> String {
    match raw.split_once("://") {
        Some((scheme, rest)) => format!("{}://{rest}", scheme.to_ascii_lowercase()),
        None => raw.to_string(),
    }
}

/// Whether a host is localhost, loopback, or in a private/local address range.
///
/// Production deep links must be reachable by the public internet, so these
/// hosts would either break for users or point at an internal service.
fn is_local_or_private_host(host: &str) -> bool {
    let host = host
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();

    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".home.arpa")
    {
        return true;
    }

    let Ok(address) = host.parse::<IpAddr>() else {
        return false;
    };

    match address {
        IpAddr::V4(address) => {
            address.is_loopback()
                || address.is_private()
                || address.is_link_local()
                || address.is_unspecified()
                || address.is_broadcast()
        }
        IpAddr::V6(address) => {
            address.is_loopback()
                || address.is_unspecified()
                || address.is_unique_local()
                || address.is_unicast_link_local()
        }
    }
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
    let raw = match non_empty(raw) {
        Some(raw) if raw.eq_ignore_ascii_case("none") => return Ok(Vec::new()),
        Some(raw) => raw,
        None => DEFAULT_INGEST_SOURCES.to_string(),
    };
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
        assert_eq!(config.environment, Environment::Development);
        assert!(config.healthcheck_url.is_none());
        assert!(config.telegram_bot_token.is_none());
        assert!(config.admin_discord_webhook.is_none());
        assert!(config.admin_telegram_chat_id.is_none());
        assert!(config.webpush_vapid_public_key.is_none());
        assert!(config.webpush_vapid_private_key.is_none());
        assert!(config.webpush_subject.is_none());
        assert!(!config.webpush_enabled());
        assert_eq!(config.poll_interval, Duration::from_secs(60));
        assert_eq!(config.dispatch_interval, Duration::from_secs(10));
        assert_eq!(config.health_interval, Duration::from_secs(60));
        assert_eq!(config.pass_reminder_interval, Duration::from_secs(300));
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
            ("RF_ENV", "production"),
            (
                "WATCHDOG_HEALTHCHECK_URL",
                "https://hc.example.com/ping/secret-token",
            ),
            ("TELEGRAM_BOT_TOKEN", "token"),
            (
                "WATCHDOG_ADMIN_DISCORD_WEBHOOK",
                "https://discord.com/api/webhooks/1/x",
            ),
            ("WATCHDOG_ADMIN_TELEGRAM_CHAT_ID", "-100123"),
            ("WATCHDOG_POLL_SECS", "30"),
            ("WATCHDOG_DISPATCH_SECS", "5"),
            ("WATCHDOG_HEALTH_SECS", "120"),
            ("PASS_REMINDER_INTERVAL_SECS", "90"),
            ("WATCHDOG_MAX_ATTEMPTS", "3"),
            ("WATCHDOG_INGEST_STALE_SECS", "3600"),
            ("WATCHDOG_INGEST_RUNNING_MAX_SECS", "1800"),
            ("WATCHDOG_INGEST_SOURCES", "rrl, broadcast_tv ,PWP,RRL"),
        ]))
        .expect("overrides");

        assert_eq!(config.database_url, "postgres://example/db");
        assert_eq!(config.api_base_url, "http://api.internal:9000");
        assert_eq!(config.public_base_url, "https://rf.example");
        assert_eq!(config.environment, Environment::Production);
        assert_eq!(
            config.healthcheck_url.as_deref(),
            Some("https://hc.example.com/ping/secret-token")
        );
        assert_eq!(config.telegram_bot_token.as_deref(), Some("token"));
        assert_eq!(
            config.admin_discord_webhook.as_deref(),
            Some("https://discord.com/api/webhooks/1/x")
        );
        assert_eq!(config.admin_telegram_chat_id.as_deref(), Some("-100123"));
        assert_eq!(config.poll_interval, Duration::from_secs(30));
        assert_eq!(config.dispatch_interval, Duration::from_secs(5));
        assert_eq!(config.health_interval, Duration::from_secs(120));
        assert_eq!(config.pass_reminder_interval, Duration::from_secs(90));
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
            ("PASS_REMINDER_INTERVAL_SECS", "59"),
            ("PASS_REMINDER_INTERVAL_SECS", "soon"),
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
    fn explicit_none_disables_ingest_monitoring() {
        for value in ["none", "NONE", " None "] {
            let config = Config::from_lookup(lookup_from(&[("WATCHDOG_INGEST_SOURCES", value)]))
                .unwrap_or_else(|error| panic!("{value:?} must disable monitoring: {error}"));
            assert!(
                config.ingest_sources.is_empty(),
                "{value:?} must disable ingest monitoring, got {:?}",
                config.ingest_sources
            );
        }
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
    fn production_rejects_default_public_base_url() {
        for value in ["http://localhost:5173", "http://localhost:5173/"] {
            let error = Config::from_lookup(lookup_from(&[
                ("RF_ENV", "production"),
                ("PUBLIC_BASE_URL", value),
            ]))
            .expect_err("the localhost default must be rejected in production");
            assert!(
                error.to_string().contains("PUBLIC_BASE_URL"),
                "{value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn production_requires_https_public_base_url() {
        for value in ["http://rf.example", "ftp://rf.example", "rf.example"] {
            let error = Config::from_lookup(lookup_from(&[
                ("RF_ENV", "production"),
                ("PUBLIC_BASE_URL", value),
            ]))
            .expect_err("a non-HTTPS PUBLIC_BASE_URL must be rejected in production");
            assert!(
                error.to_string().contains("PUBLIC_BASE_URL"),
                "{value:?} produced an unrelated error: {error}"
            );
        }

        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", "production"),
            ("PUBLIC_BASE_URL", "https://rf.example"),
        ]))
        .expect("an HTTPS production origin is accepted");
        assert_eq!(config.environment, Environment::Production);
    }

    #[test]
    fn production_normalizes_scheme_case() {
        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", "production"),
            ("PUBLIC_BASE_URL", "HTTPS://rf.example/path"),
        ]))
        .expect("an uppercase HTTPS scheme must be accepted");
        assert_eq!(config.public_base_url, "https://rf.example/path");
    }

    #[test]
    fn production_rejects_local_loopback_and_private_public_base_urls() {
        for value in [
            "https://localhost",
            "https://LOCALHOST:5173",
            "https://api.localhost",
            "https://127.0.0.1",
            "https://127.12.34.56",
            "https://[::1]",
            "https://10.0.0.5",
            "https://172.16.1.5",
            "https://192.168.1.5",
            "https://169.254.1.5",
            "https://0.0.0.0",
            "https://[fd00::1]",
            "https://[fe80::1]",
            "https://rf.internal",
            "https://rf.local",
            "https://rf.home.arpa",
        ] {
            let error = Config::from_lookup(lookup_from(&[
                ("RF_ENV", "production"),
                ("PUBLIC_BASE_URL", value),
            ]))
            .expect_err("a local or private PUBLIC_BASE_URL must be rejected");
            assert!(
                error.to_string().contains("PUBLIC_BASE_URL"),
                "{value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn production_rejects_empty_public_base_url() {
        // An explicit empty value falls back to the localhost default, which
        // production rejects instead of treating it as unset.
        for value in ["", "   "] {
            let error = Config::from_lookup(lookup_from(&[
                ("RF_ENV", "production"),
                ("PUBLIC_BASE_URL", value),
            ]))
            .expect_err("an empty PUBLIC_BASE_URL must be rejected in production");
            assert!(
                error.to_string().contains("PUBLIC_BASE_URL"),
                "{value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn development_allows_the_default_public_base_url() {
        let config = Config::from_lookup(lookup_from(&[("RF_ENV", "development")]))
            .expect("development defaults");
        assert_eq!(config.environment, Environment::Development);
        assert!(config.uses_default_public_base_url());
    }

    #[test]
    fn rejects_unknown_environment() {
        for value in ["", " ", "staging", "prod"] {
            let error = Config::from_lookup(lookup_from(&[("RF_ENV", value)]))
                .expect_err("an unknown or empty RF_ENV must be rejected");
            assert!(
                error.to_string().contains("RF_ENV"),
                "{value:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn absent_environment_defaults_to_development() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert_eq!(config.environment, Environment::Development);
    }

    #[test]
    fn parses_environment_case_insensitively() {
        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", " PRODUCTION "),
            ("PUBLIC_BASE_URL", "https://rf.example"),
        ]))
        .expect("case-insensitive production");
        assert_eq!(config.environment, Environment::Production);
    }

    #[test]
    fn debug_redacts_secrets() {
        let config = Config::from_lookup(lookup_from(&[
            (
                "DATABASE_URL",
                "postgres://db-user:db-password@localhost/rf",
            ),
            (
                "WATCHDOG_HEALTHCHECK_URL",
                "https://hc.example.com/ping/secret-healthcheck-token",
            ),
            ("TELEGRAM_BOT_TOKEN", "secret-token"),
            (
                "WATCHDOG_ADMIN_DISCORD_WEBHOOK",
                "https://discord.com/api/webhooks/1/secret-webhook",
            ),
            ("WEBPUSH_VAPID_PRIVATE_KEY", "secret-vapid-private-key"),
        ]))
        .expect("config");

        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("db-password"));
        assert!(!debug.contains("secret-token"));
        assert!(!debug.contains("secret-webhook"));
        assert!(!debug.contains("secret-healthcheck-token"));
        assert!(!debug.contains("secret-vapid-private-key"));
    }

    #[test]
    fn webpush_config_requires_valid_complete_vapid_keys_and_redacts_private() {
        let public = "B".repeat(87);
        let private = format!("SUPERSECRET{}", "A".repeat(32));
        assert_eq!(private.len(), 43);
        let config = Config::from_lookup(lookup_from(&[
            ("WEBPUSH_VAPID_PUBLIC_KEY", public.as_str()),
            ("WEBPUSH_VAPID_PRIVATE_KEY", private.as_str()),
            ("WEBPUSH_SUBJECT", "mailto:admin@example.test"),
        ]))
        .expect("webpush config");
        assert!(config.webpush_enabled());
        assert_eq!(
            config.webpush_subject.as_deref(),
            Some("mailto:admin@example.test")
        );
        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(private.as_str()));
        assert!(!debug.contains("SUPERSECRET"));

        let cases = [
            ("", ""),
            (public.as_str(), ""),
            ("", private.as_str()),
            ("short", private.as_str()),
            (&"B".repeat(79), private.as_str()),
            (public.as_str(), "short"),
            (public.as_str(), &"P".repeat(42)),
            (public.as_str(), &"P".repeat(44)),
            (public.as_str(), &format!("{}=", "P".repeat(42))),
        ];
        for (public_value, private_value) in cases {
            let config = Config::from_lookup(lookup_from(&[
                ("WEBPUSH_VAPID_PUBLIC_KEY", public_value),
                ("WEBPUSH_VAPID_PRIVATE_KEY", private_value),
            ]))
            .expect("incomplete keys must not fail parsing");
            assert!(
                !config.webpush_enabled(),
                "public={public_value:?} private={private_value:?} must disable WebPush"
            );
        }

        let invalid = Config::from_lookup(lookup_from(&[
            ("WEBPUSH_VAPID_PUBLIC_KEY", &format!("{}=", "B".repeat(86))),
            ("WEBPUSH_VAPID_PRIVATE_KEY", private.as_str()),
        ]))
        .expect("invalid keys must not fail parsing");
        assert!(!invalid.webpush_enabled());
    }
}
