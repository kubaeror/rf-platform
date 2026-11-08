//! Worker configuration read from the environment.
//!
//! [`Config::from_lookup`] accepts an arbitrary lookup function so tests can
//! build configuration without mutating the process environment. A missing
//! `DATABASE_URL` is only rejected by [`Config::from_env`]; this keeps the
//! lookup-based constructor usable for parser and default tests.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, bail};

/// Deployment environment selected by `RF_ENV`. Production enables fail-closed
/// validation so an unsafe configuration stops the worker at startup.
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
            other => bail!("RF_ENV must be development or production, got {other:?}"),
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

/// Default `LIVE_USER_AGENT`.
pub const DEFAULT_USER_AGENT: &str = "rf-platform-live-workers/0.1 (+https://<host>)";
/// Default `LIVE_HTTP_TIMEOUT_SECS`.
pub const DEFAULT_HTTP_TIMEOUT_SECS: u64 = 30;
/// Default `LIVE_BRANDMEISTER_INTERVAL_SECS` (the source asks for 15 minutes).
pub const DEFAULT_BRANDMEISTER_INTERVAL_SECS: u64 = 900;
/// Default `LIVE_FM_POLAND_INTERVAL_SECS`.
pub const DEFAULT_FM_POLAND_INTERVAL_SECS: u64 = 600;
/// Default `LIVE_WEBSDR_INTERVAL_SECS`.
pub const DEFAULT_WEBSDR_INTERVAL_SECS: u64 = 300;
/// Default `LIVE_WEBSDR_TIMEOUT_SECS`.
pub const DEFAULT_WEBSDR_TIMEOUT_SECS: u64 = 10;
/// Default `SONDEHUB_TOPIC`.
pub const DEFAULT_SONDEHUB_TOPIC: &str = "sondes/#";
/// Default `SONDEHUB_MAX_RECONNECT_SECS`.
pub const DEFAULT_SONDEHUB_MAX_RECONNECT_SECS: u64 = 60;
/// Default `SONDEHUB_ONCE_SECS`; `--once` streams for this long.
pub const DEFAULT_SONDEHUB_ONCE_SECS: u64 = 30;

/// Poland bounding box used to accept new radiosondes by default.
pub const DEFAULT_SONDEHUB_BBOX: Bbox = Bbox {
    min_lon: 10.0,
    min_lat: 45.0,
    max_lon: 28.0,
    max_lat: 58.0,
};

/// Geographic bounding box (`min_lon,min_lat,max_lon,max_lat`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bbox {
    pub min_lon: f64,
    pub min_lat: f64,
    pub max_lon: f64,
    pub max_lat: f64,
}

impl Default for Bbox {
    fn default() -> Self {
        DEFAULT_SONDEHUB_BBOX
    }
}

impl Bbox {
    /// Parse `min_lon,min_lat,max_lon,max_lat`, rejecting non-finite values and
    /// inverted or out-of-range boxes.
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            bail!(
                "SONDEHUB_BBOX must be four comma-separated numbers: \
                 min_lon,min_lat,max_lon,max_lat"
            );
        }

        let mut values = [0.0_f64; 4];
        for (index, part) in parts.iter().enumerate() {
            values[index] = part
                .parse::<f64>()
                .with_context(|| format!("SONDEHUB_BBOX component {part:?} is not a number"))?;
        }

        Self::from_values(values)
    }

    fn from_values([min_lon, min_lat, max_lon, max_lat]: [f64; 4]) -> anyhow::Result<Self> {
        if ![min_lon, min_lat, max_lon, max_lat]
            .iter()
            .all(|value| value.is_finite())
        {
            bail!("SONDEHUB_BBOX values must be finite");
        }
        if !(-180.0..=180.0).contains(&min_lon) || !(-180.0..=180.0).contains(&max_lon) {
            bail!("SONDEHUB_BBOX longitudes must be between -180 and 180");
        }
        if !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
            bail!("SONDEHUB_BBOX latitudes must be between -90 and 90");
        }
        if min_lon >= max_lon || min_lat >= max_lat {
            bail!("SONDEHUB_BBOX must satisfy min_lon < max_lon and min_lat < max_lat");
        }

        Ok(Self {
            min_lon,
            min_lat,
            max_lon,
            max_lat,
        })
    }

    /// Whether a point falls inside the box (inclusive edges).
    ///
    /// The argument order is `(lon, lat)`, matching the `min_lon,min_lat,
    /// max_lon,max_lat` configuration order and the API's `bbox` parameter.
    pub fn contains(&self, lon: f64, lat: f64) -> bool {
        lon >= self.min_lon && lon <= self.max_lon && lat >= self.min_lat && lat <= self.max_lat
    }
}

impl FromStr for Bbox {
    type Err = anyhow::Error;

    fn from_str(raw: &str) -> anyhow::Result<Self> {
        Self::parse(raw)
    }
}

/// Runtime configuration shared by every live source task.
///
/// Poll intervals are validated against their documented minimums (the default
/// value for BrandMeister, FM Poland, and WebSDR). Values below the minimum are
/// rejected at startup rather than silently polled faster; there is no
/// production override. Tests that need faster cadences use fixtures instead.
#[derive(Clone)]
pub struct Config {
    /// PostgreSQL connection string (`DATABASE_URL`, required at runtime).
    pub database_url: String,
    /// Contactable User-Agent sent with every request (`LIVE_USER_AGENT`).
    pub user_agent: String,
    /// Per-request HTTP timeout (`LIVE_HTTP_TIMEOUT_SECS`).
    pub http_timeout: Duration,
    /// BrandMeister poll interval (`LIVE_BRANDMEISTER_INTERVAL_SECS`).
    pub brandmeister_interval: Duration,
    /// FM Poland poll interval (`LIVE_FM_POLAND_INTERVAL_SECS`).
    pub fm_poland_interval: Duration,
    /// WebSDR health-check interval (`LIVE_WEBSDR_INTERVAL_SECS`).
    pub web_sdr_interval: Duration,
    /// Per-receiver WebSDR timeout (`LIVE_WEBSDR_TIMEOUT_SECS`).
    pub web_sdr_timeout: Duration,
    /// Allow private/loopback WebSDR URLs (`WEBSDR_ALLOW_PRIVATE`, dev only).
    pub websdr_allow_private: bool,
    /// Enable the SondeHub stream (`SONDEHUB_ENABLED`).
    pub sondehub_enabled: bool,
    /// Bounding box used to accept new sondes (`SONDEHUB_BBOX`).
    pub sondehub_bbox: Bbox,
    /// MQTT subscription topic (`SONDEHUB_TOPIC`).
    pub sondehub_topic: String,
    /// Reconnect backoff cap (`SONDEHUB_MAX_RECONNECT_SECS`).
    pub sondehub_max_reconnect: Duration,
    /// How long `--once` streams from SondeHub (`SONDEHUB_ONCE_SECS`).
    pub sondehub_once: Duration,
    /// Deployment environment (`RF_ENV`, default `development`).
    pub environment: Environment,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("user_agent", &self.user_agent)
            .field("http_timeout", &self.http_timeout)
            .field("brandmeister_interval", &self.brandmeister_interval)
            .field("fm_poland_interval", &self.fm_poland_interval)
            .field("web_sdr_interval", &self.web_sdr_interval)
            .field("web_sdr_timeout", &self.web_sdr_timeout)
            .field("websdr_allow_private", &self.websdr_allow_private)
            .field("sondehub_enabled", &self.sondehub_enabled)
            .field("sondehub_bbox", &self.sondehub_bbox)
            .field("sondehub_topic", &self.sondehub_topic)
            .field("sondehub_max_reconnect", &self.sondehub_max_reconnect)
            .field("sondehub_once", &self.sondehub_once)
            .field("environment", &self.environment)
            .finish()
    }
}

impl Config {
    /// Build a configuration from the process environment.
    pub fn from_env() -> anyhow::Result<Self> {
        let config = Self::from_lookup(|key| std::env::var(key).ok())?;
        if config.database_url.is_empty() {
            bail!("DATABASE_URL must be set");
        }
        config.validate_for_environment()?;
        Ok(config)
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
        let user_agent =
            non_empty(lookup("LIVE_USER_AGENT")).unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
        let http_timeout = parse_duration(
            lookup("LIVE_HTTP_TIMEOUT_SECS"),
            "LIVE_HTTP_TIMEOUT_SECS",
            DEFAULT_HTTP_TIMEOUT_SECS,
            1,
        )?;
        let brandmeister_interval = parse_duration(
            lookup("LIVE_BRANDMEISTER_INTERVAL_SECS"),
            "LIVE_BRANDMEISTER_INTERVAL_SECS",
            DEFAULT_BRANDMEISTER_INTERVAL_SECS,
            DEFAULT_BRANDMEISTER_INTERVAL_SECS,
        )?;
        let fm_poland_interval = parse_duration(
            lookup("LIVE_FM_POLAND_INTERVAL_SECS"),
            "LIVE_FM_POLAND_INTERVAL_SECS",
            DEFAULT_FM_POLAND_INTERVAL_SECS,
            DEFAULT_FM_POLAND_INTERVAL_SECS,
        )?;
        let web_sdr_interval = parse_duration(
            lookup("LIVE_WEBSDR_INTERVAL_SECS"),
            "LIVE_WEBSDR_INTERVAL_SECS",
            DEFAULT_WEBSDR_INTERVAL_SECS,
            DEFAULT_WEBSDR_INTERVAL_SECS,
        )?;
        let web_sdr_timeout = parse_duration(
            lookup("LIVE_WEBSDR_TIMEOUT_SECS"),
            "LIVE_WEBSDR_TIMEOUT_SECS",
            DEFAULT_WEBSDR_TIMEOUT_SECS,
            1,
        )?;
        let websdr_allow_private =
            parse_bool(lookup("WEBSDR_ALLOW_PRIVATE"), "WEBSDR_ALLOW_PRIVATE")?.unwrap_or(false);
        let sondehub_enabled =
            parse_bool(lookup("SONDEHUB_ENABLED"), "SONDEHUB_ENABLED")?.unwrap_or(true);
        let sondehub_bbox = match non_empty(lookup("SONDEHUB_BBOX")) {
            Some(raw) => Bbox::parse(&raw)?,
            None => Bbox::default(),
        };
        let sondehub_topic = non_empty(lookup("SONDEHUB_TOPIC"))
            .unwrap_or_else(|| DEFAULT_SONDEHUB_TOPIC.to_string());
        let sondehub_max_reconnect = parse_duration(
            lookup("SONDEHUB_MAX_RECONNECT_SECS"),
            "SONDEHUB_MAX_RECONNECT_SECS",
            DEFAULT_SONDEHUB_MAX_RECONNECT_SECS,
            1,
        )?;
        let sondehub_once = parse_duration(
            lookup("SONDEHUB_ONCE_SECS"),
            "SONDEHUB_ONCE_SECS",
            DEFAULT_SONDEHUB_ONCE_SECS,
            1,
        )?;
        // An explicitly present but empty `RF_ENV=` is invalid. Only an
        // absent variable selects the development default.
        let environment = match lookup("RF_ENV") {
            Some(raw) => Environment::parse(&raw)?,
            None => Environment::Development,
        };

        Ok(Self {
            database_url,
            user_agent,
            http_timeout,
            brandmeister_interval,
            fm_poland_interval,
            web_sdr_interval,
            web_sdr_timeout,
            websdr_allow_private,
            sondehub_enabled,
            sondehub_bbox,
            sondehub_topic,
            sondehub_max_reconnect,
            sondehub_once,
            environment,
        })
    }

    /// Reject configurations that are unsafe for the selected environment.
    /// `from_env` calls this after building the config so a production worker
    /// never starts with the WebSDR private-address escape hatch enabled.
    pub fn validate_for_environment(&self) -> anyhow::Result<()> {
        if self.environment.is_production() {
            anyhow::ensure!(
                !self.websdr_allow_private,
                "WEBSDR_ALLOW_PRIVATE must be false when RF_ENV=production"
            );
        }
        Ok(())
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

fn parse_duration(
    raw: Option<String>,
    key: &str,
    default_secs: u64,
    min_secs: u64,
) -> anyhow::Result<Duration> {
    let secs = parse_env::<u64>(raw, key)?.unwrap_or(default_secs);
    if secs < min_secs {
        bail!("{key} must be at least {min_secs} seconds (source rate limit)");
    }
    Ok(Duration::from_secs(secs))
}

fn parse_bool(raw: Option<String>, key: &str) -> anyhow::Result<Option<bool>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(Some(true)),
        "0" | "false" | "no" | "off" => Ok(Some(false)),
        _ => bail!("{key} has invalid boolean value {raw:?}"),
    }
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
    fn config_defaults_match_source_limits() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert_eq!(config.brandmeister_interval, Duration::from_secs(900));
        assert_eq!(config.fm_poland_interval, Duration::from_secs(600));
        assert_eq!(config.web_sdr_interval, Duration::from_secs(300));
        assert_eq!(config.http_timeout, Duration::from_secs(30));
        assert!(!config.websdr_allow_private);
        assert_eq!(config.sondehub_topic, "sondes/#");
    }

    #[test]
    fn applies_all_documented_defaults() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert!(config.database_url.is_empty());
        assert_eq!(config.user_agent, DEFAULT_USER_AGENT);
        assert_eq!(config.web_sdr_timeout, Duration::from_secs(10));
        assert!(config.sondehub_enabled);
        assert_eq!(
            config.sondehub_bbox,
            Bbox {
                min_lon: 10.0,
                min_lat: 45.0,
                max_lon: 28.0,
                max_lat: 58.0,
            }
        );
        assert_eq!(config.sondehub_max_reconnect, Duration::from_secs(60));
        assert_eq!(config.sondehub_once, Duration::from_secs(30));
    }

    #[test]
    fn default_user_agent_is_contactable() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert_eq!(
            config.user_agent,
            "rf-platform-live-workers/0.1 (+https://<host>)"
        );
    }

    #[test]
    fn reads_overrides() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://example/db"),
            ("LIVE_USER_AGENT", "test-agent/1.0"),
            ("LIVE_HTTP_TIMEOUT_SECS", "5"),
            ("LIVE_BRANDMEISTER_INTERVAL_SECS", "1800"),
            ("LIVE_FM_POLAND_INTERVAL_SECS", "1200"),
            ("LIVE_WEBSDR_INTERVAL_SECS", "600"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "3"),
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("SONDEHUB_ENABLED", "false"),
            ("SONDEHUB_BBOX", "12,49,25,55"),
            ("SONDEHUB_TOPIC", "sondes/PL/#"),
            ("SONDEHUB_MAX_RECONNECT_SECS", "120"),
            ("SONDEHUB_ONCE_SECS", "5"),
        ]))
        .expect("overrides");

        assert_eq!(config.database_url, "postgres://example/db");
        assert_eq!(config.user_agent, "test-agent/1.0");
        assert_eq!(config.http_timeout, Duration::from_secs(5));
        assert_eq!(config.brandmeister_interval, Duration::from_secs(1800));
        assert_eq!(config.fm_poland_interval, Duration::from_secs(1200));
        assert_eq!(config.web_sdr_interval, Duration::from_secs(600));
        assert_eq!(config.web_sdr_timeout, Duration::from_secs(3));
        assert!(config.websdr_allow_private);
        assert!(!config.sondehub_enabled);
        assert_eq!(
            config.sondehub_bbox,
            Bbox {
                min_lon: 12.0,
                min_lat: 49.0,
                max_lon: 25.0,
                max_lat: 55.0,
            }
        );
        assert_eq!(config.sondehub_topic, "sondes/PL/#");
        assert_eq!(config.sondehub_max_reconnect, Duration::from_secs(120));
        assert_eq!(config.sondehub_once, Duration::from_secs(5));
    }

    #[test]
    fn blank_values_fall_back_to_defaults() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "  "),
            ("LIVE_USER_AGENT", ""),
            ("LIVE_HTTP_TIMEOUT_SECS", " "),
            ("SONDEHUB_ENABLED", ""),
        ]))
        .expect("blank values");

        assert!(config.database_url.is_empty());
        assert_eq!(config.user_agent, DEFAULT_USER_AGENT);
        assert_eq!(config.http_timeout, Duration::from_secs(30));
        assert!(config.sondehub_enabled);
    }

    #[test]
    fn rejects_invalid_bboxes() {
        for raw in [
            "10,45,28",
            "10,45,28,58,60",
            "10,45,oops,58",
            "28,45,10,58",
            "10,58,28,45",
            "10,45,10,58",
            "200,45,28,58",
            "10,95,28,58",
            "NaN,45,28,58",
            "inf,45,28,58",
        ] {
            let error = Config::from_lookup(lookup_from(&[("SONDEHUB_BBOX", raw)]))
                .expect_err("invalid bbox must be rejected");
            assert!(
                error.to_string().contains("SONDEHUB_BBOX"),
                "{raw:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn accepts_bbox_with_whitespace() {
        let config = Config::from_lookup(lookup_from(&[("SONDEHUB_BBOX", " 10 , 45 , 28 , 58 ")]))
            .expect("bbox with whitespace");
        assert_eq!(config.sondehub_bbox, Bbox::default());
    }

    #[test]
    fn rejects_invalid_numbers_booleans_and_short_intervals() {
        let error = Config::from_lookup(lookup_from(&[("LIVE_HTTP_TIMEOUT_SECS", "soon")]))
            .expect_err("invalid timeout");
        assert!(error.to_string().contains("LIVE_HTTP_TIMEOUT_SECS"));

        let error = Config::from_lookup(lookup_from(&[("WEBSDR_ALLOW_PRIVATE", "maybe")]))
            .expect_err("invalid boolean");
        assert!(error.to_string().contains("WEBSDR_ALLOW_PRIVATE"));

        let error = Config::from_lookup(lookup_from(&[("LIVE_BRANDMEISTER_INTERVAL_SECS", "60")]))
            .expect_err("too-frequent BrandMeister polling");
        assert!(
            error
                .to_string()
                .contains("LIVE_BRANDMEISTER_INTERVAL_SECS")
        );

        let error = Config::from_lookup(lookup_from(&[("LIVE_FM_POLAND_INTERVAL_SECS", "59")]))
            .expect_err("too-frequent FM Poland polling");
        assert!(error.to_string().contains("LIVE_FM_POLAND_INTERVAL_SECS"));

        let error = Config::from_lookup(lookup_from(&[("LIVE_WEBSDR_INTERVAL_SECS", "10")]))
            .expect_err("too-frequent WebSDR checks");
        assert!(error.to_string().contains("LIVE_WEBSDR_INTERVAL_SECS"));
    }

    #[test]
    fn bbox_contains_edges_and_rejects_outside_points() {
        let bbox = Bbox::default();
        // (lon, lat) argument order.
        assert!(bbox.contains(21.0, 52.0));
        assert!(bbox.contains(10.0, 45.0));
        assert!(!bbox.contains(21.0, 44.9));
        assert!(!bbox.contains(28.1, 52.0));
        assert!(
            !bbox.contains(52.0, 21.0),
            "swapped arguments must not pass"
        );
    }

    #[test]
    fn debug_redacts_database_url() {
        let config = Config::from_lookup(lookup_from(&[(
            "DATABASE_URL",
            "postgres://db-user:db-password@localhost/rf",
        )]))
        .expect("config");

        let debug = format!("{config:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("db-password"));
    }

    #[test]
    fn production_rejects_private_websdr() {
        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", "production"),
            ("WEBSDR_ALLOW_PRIVATE", "true"),
        ]))
        .expect("config parses");

        let error = config
            .validate_for_environment()
            .expect_err("production must reject private WebSDR URLs");
        assert!(
            error.to_string().contains("WEBSDR_ALLOW_PRIVATE"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn production_allows_public_websdr() {
        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", "production"),
            ("WEBSDR_ALLOW_PRIVATE", "false"),
        ]))
        .expect("config parses");

        config
            .validate_for_environment()
            .expect("production with private WebSDR URLs disabled is valid");
    }

    #[test]
    fn development_allows_private_websdr() {
        let config = Config::from_lookup(lookup_from(&[
            ("RF_ENV", "development"),
            ("WEBSDR_ALLOW_PRIVATE", "true"),
        ]))
        .expect("config parses");

        config
            .validate_for_environment()
            .expect("development keeps the private WebSDR escape hatch");
    }

    #[test]
    fn unknown_environment_is_rejected() {
        for raw in ["", " ", "staging"] {
            let error = Config::from_lookup(lookup_from(&[("RF_ENV", raw)]))
                .expect_err("unknown or empty RF_ENV must be rejected");
            assert!(error.to_string().contains("RF_ENV"));
        }
    }

    #[test]
    fn absent_environment_defaults_to_development() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert_eq!(config.environment, Environment::Development);
    }

    #[test]
    fn environment_is_case_insensitive() {
        let config =
            Config::from_lookup(lookup_from(&[("RF_ENV", "  Production ")])).expect("config");
        assert_eq!(config.environment, Environment::Production);
    }
}
