//! Worker configuration read from the environment.
//!
//! [`Config::from_lookup`] accepts an arbitrary lookup function so tests can
//! build configuration without mutating the process environment. A missing
//! `DATABASE_URL` is only rejected by [`Config::from_env`]; this keeps the
//! lookup-based constructor usable for parser and default tests.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;
use std::sync::Once;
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
/// Default BrandMeister device endpoint (`LIVE_BRANDMEISTER_URL`).
pub const DEFAULT_BRANDMEISTER_URL: &str =
    "https://api.brandmeister.network/v2/device?repeater=true";
/// Default FM Poland node endpoint (`LIVE_FM_POLAND_URL`), HTTPS first.
pub const DEFAULT_FM_POLAND_URL: &str = "https://reflector.fm-poland.pl/api/";
/// Default SondeHub presigned endpoint (`SONDEHUB_PRESIGNED_URL`).
pub const DEFAULT_SONDEHUB_PRESIGNED_URL: &str = "https://api.v2.sondehub.org/sondes/websocket";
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
/// Default APRS-IS server (Tier 2, Poland).
pub const DEFAULT_APRS_SERVER: &str = "poland.aprs2.net";
/// Fallback APRS-IS server.
pub const DEFAULT_APRS_FALLBACK_SERVER: &str = "euro.aprs2.net";
/// Default APRS-IS filter port.
pub const DEFAULT_APRS_PORT: u16 = 14580;
/// Default APRS area filter with a 0.2° margin around Poland.
pub const DEFAULT_APRS_FILTER: &str = "a/55.2/13.8/48.8/24.8";
/// Default APRS client-side bounding box (`min_lon,min_lat,max_lon,max_lat`).
pub const DEFAULT_APRS_BBOX: Bbox = Bbox {
    min_lon: 13.8,
    min_lat: 48.8,
    max_lon: 24.8,
    max_lat: 55.2,
};
/// Default WebSDR import bbox: Poland plus a small margin.
pub const DEFAULT_WEBSDR_IMPORT_BBOX: Bbox = Bbox {
    min_lon: 14.0,
    min_lat: 49.0,
    max_lon: 24.5,
    max_lat: 55.0,
};
/// Default APRS-IS application name (one word, no spaces).
pub const DEFAULT_APRS_APP_NAME: &str = "rf-platform-live-workers";
/// Default APRS-IS application version (one word, no spaces).
pub const DEFAULT_APRS_APP_VERSION: &str = "0.1";
/// Default APRS read timeout: three 20 s server heartbeats.
pub const DEFAULT_APRS_READ_TIMEOUT_SECS: u64 = 90;
/// Default APRS reconnect cap.
pub const DEFAULT_APRS_MAX_RECONNECT_SECS: u64 = 300;
/// Default APRS reconnect base in milliseconds.
pub const DEFAULT_APRS_RECONNECT_BASE_MS: u64 = 1_000;
/// Default APRS heartbeat cadence while logged in.
pub const DEFAULT_APRS_HEARTBEAT_SECS: u64 = 60;
/// A logged-in APRS session this old resets the reconnect backoff.
pub const DEFAULT_APRS_STABLE_SECS: u64 = 60;
/// Default APRS retention (24-48 h window).
pub const DEFAULT_APRS_RETENTION_HOURS: u64 = 36;
/// Default APRS `--once` stream duration.
pub const DEFAULT_APRS_ONCE_SECS: u64 = 30;
/// Default APRS upsert batch size.
pub const DEFAULT_APRS_BATCH_SIZE: usize = 200;
/// Default APRS partial-batch flush interval.
pub const DEFAULT_APRS_FLUSH_INTERVAL_SECS: u64 = 2;
/// Default APRS maximum packet age.
pub const DEFAULT_APRS_MAX_PACKET_AGE_SECS: u64 = 24 * 60 * 60;
/// Default Meshtastic poll interval.
pub const DEFAULT_MESHTASTIC_INTERVAL_SECS: u64 = 120;
/// Default maximum Meshtastic response body.
pub const DEFAULT_MESHTASTIC_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Default MeshCore poll interval (15 minutes: 13 MiB gzip per full snapshot).
pub const DEFAULT_MESHCORE_INTERVAL_SECS: u64 = 900;
/// Default maximum MeshCore response body.
pub const DEFAULT_MESHCORE_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Default mesh position-history retention.
pub const DEFAULT_MESH_POSITION_RETENTION_DAYS: u64 = 30;
/// Public Meshtastic/MeshMap snapshot endpoint.
pub const DEFAULT_MESHTASTIC_URL: &str = "https://meshmap.net/nodes.json";
/// Public MeshCore map snapshot endpoint.
pub const DEFAULT_MESHCORE_URL: &str = "https://map.meshcore.io/api/v1/nodes";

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
        Self::parse_named(raw, "SONDEHUB_BBOX")
    }

    fn parse_named(raw: &str, key: &str) -> anyhow::Result<Self> {
        let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            bail!(
                "{key} must be four comma-separated numbers: \
                 min_lon,min_lat,max_lon,max_lat"
            );
        }

        let mut values = [0.0_f64; 4];
        for (index, part) in parts.iter().enumerate() {
            values[index] = part
                .parse::<f64>()
                .with_context(|| format!("{key} component {part:?} is not a number"))?;
        }

        Self::from_values(values, key)
    }

    fn from_values(
        [min_lon, min_lat, max_lon, max_lat]: [f64; 4],
        key: &str,
    ) -> anyhow::Result<Self> {
        if ![min_lon, min_lat, max_lon, max_lat]
            .iter()
            .all(|value| value.is_finite())
        {
            bail!("{key} values must be finite");
        }
        if !(-180.0..=180.0).contains(&min_lon) || !(-180.0..=180.0).contains(&max_lon) {
            bail!("{key} longitudes must be between -180 and 180");
        }
        if !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
            bail!("{key} latitudes must be between -90 and 90");
        }
        if min_lon >= max_lon || min_lat >= max_lat {
            bail!("{key} must satisfy min_lon < max_lon and min_lat < max_lat");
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
    /// BrandMeister device endpoint (`LIVE_BRANDMEISTER_URL`).
    pub brandmeister_url: String,
    /// FM Poland poll interval (`LIVE_FM_POLAND_INTERVAL_SECS`).
    pub fm_poland_interval: Duration,
    /// FM Poland node endpoint (`LIVE_FM_POLAND_URL`), HTTPS by default.
    pub fm_poland_url: String,
    /// Explicit opt-in for an `http://` FM Poland endpoint
    /// (`FM_POLAND_ALLOW_INSECURE_HTTP`, default false).
    pub fm_poland_allow_insecure_http: bool,
    /// WebSDR health-check interval (`LIVE_WEBSDR_INTERVAL_SECS`).
    pub web_sdr_interval: Duration,
    /// Per-receiver WebSDR timeout (`LIVE_WEBSDR_TIMEOUT_SECS`).
    pub web_sdr_timeout: Duration,
    /// Allow private/loopback WebSDR URLs (`WEBSDR_ALLOW_PRIVATE`, dev only).
    pub websdr_allow_private: bool,
    /// Bounding box for the curated WebSDR/Kiwi import (`WEBSDR_IMPORT_BBOX`).
    pub websdr_import_bbox: Bbox,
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
    /// SondeHub presigned endpoint (`SONDEHUB_PRESIGNED_URL`); never cached.
    pub sondehub_presigned_url: String,
    /// Enable the APRS-IS stream (`APRS_ENABLED`, default false).
    pub aprs_enabled: bool,
    /// APRS-IS server host (`APRS_SERVER`).
    pub aprs_server: String,
    /// APRS-IS fallback host (`APRS_FALLBACK_SERVER`).
    pub aprs_fallback_server: String,
    /// APRS-IS filtered port (`APRS_PORT`, must be 14580).
    pub aprs_port: u16,
    /// Licensed sponsor callsign (`APRS_CALLSIGN`); required to enable APRS.
    pub aprs_callsign: String,
    /// Receive-only passcode (`APRS_PASSCODE`, must be `-1`).
    pub aprs_passcode: String,
    /// APRS-IS login-line area filter (`APRS_FILTER`).
    pub aprs_filter: String,
    /// Client-side position filter (`APRS_BBOX`).
    pub aprs_bbox: Bbox,
    /// APRS application name (`APRS_APP_NAME`).
    pub aprs_app_name: String,
    /// APRS application version (`APRS_APP_VERSION`).
    pub aprs_app_version: String,
    /// APRS read timeout (`APRS_READ_TIMEOUT_SECS`).
    pub aprs_read_timeout: Duration,
    /// APRS reconnect cap (`APRS_MAX_RECONNECT_SECS`).
    pub aprs_max_reconnect: Duration,
    /// APRS reconnect base delay (`APRS_RECONNECT_BASE_MS`).
    pub aprs_reconnect_base: Duration,
    /// APRS heartbeat cadence while logged in (`APRS_HEARTBEAT_SECS`).
    pub aprs_heartbeat_interval: Duration,
    /// A logged-in session this old resets the reconnect backoff
    /// (`APRS_STABLE_SECS`).
    pub aprs_stable_session: Duration,
    /// APRS retention in hours (`APRS_RETENTION_HOURS`, 24-48).
    pub aprs_retention_hours: i64,
    /// How long `--once` streams from APRS-IS (`APRS_ONCE_SECS`).
    pub aprs_once: Duration,
    /// Upsert batch size (`APRS_BATCH_SIZE`).
    pub aprs_batch_size: usize,
    /// Partial-batch flush interval (`APRS_FLUSH_INTERVAL_SECS`).
    pub aprs_flush_interval: Duration,
    /// Maximum accepted packet age (`APRS_MAX_PACKET_AGE_SECS`).
    pub aprs_max_packet_age_secs: u64,
    /// Enable the Meshtastic poller (`LIVE_MESHTASTIC_ENABLED`, default true).
    pub meshtastic_enabled: bool,
    /// Meshtastic poll interval (`LIVE_MESHTASTIC_INTERVAL_SECS`, min 60).
    pub meshtastic_interval: Duration,
    /// Meshtastic response body cap (`LIVE_MESHTASTIC_MAX_BYTES`, min 4 MiB).
    pub meshtastic_max_bytes: u64,
    /// Meshtastic snapshot URL (`LIVE_MESHTASTIC_URL`, test override only).
    pub meshtastic_url: String,
    /// Enable the MeshCore poller (`LIVE_MESHCORE_ENABLED`, default false).
    pub meshcore_enabled: bool,
    /// MeshCore poll interval (`LIVE_MESHCORE_INTERVAL_SECS`, min 300).
    pub meshcore_interval: Duration,
    /// MeshCore response body cap (`LIVE_MESHCORE_MAX_BYTES`, min 16 MiB).
    pub meshcore_max_bytes: u64,
    /// MeshCore snapshot URL (`LIVE_MESHCORE_URL`, test override only).
    pub meshcore_url: String,
    /// Position-history retention (`LIVE_MESH_POSITION_RETENTION_DAYS`, min 7).
    pub mesh_position_retention_days: i64,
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
            .field(
                "brandmeister_url",
                &crate::redact::redacted_url(&self.brandmeister_url),
            )
            .field("fm_poland_interval", &self.fm_poland_interval)
            .field(
                "fm_poland_url",
                &crate::redact::redacted_url(&self.fm_poland_url),
            )
            .field(
                "fm_poland_allow_insecure_http",
                &self.fm_poland_allow_insecure_http,
            )
            .field("web_sdr_interval", &self.web_sdr_interval)
            .field("web_sdr_timeout", &self.web_sdr_timeout)
            .field("websdr_allow_private", &self.websdr_allow_private)
            .field("websdr_import_bbox", &self.websdr_import_bbox)
            .field("sondehub_enabled", &self.sondehub_enabled)
            .field("sondehub_bbox", &self.sondehub_bbox)
            .field("sondehub_topic", &self.sondehub_topic)
            .field("sondehub_max_reconnect", &self.sondehub_max_reconnect)
            .field("sondehub_once", &self.sondehub_once)
            .field(
                "sondehub_presigned_url",
                &crate::redact::redacted_url(&self.sondehub_presigned_url),
            )
            .field("aprs_enabled", &self.aprs_enabled)
            .field("aprs_server", &self.aprs_server)
            .field("aprs_fallback_server", &self.aprs_fallback_server)
            .field("aprs_port", &self.aprs_port)
            .field("aprs_callsign", &self.aprs_callsign)
            .field("aprs_passcode", &"<redacted>")
            .field("aprs_filter", &self.aprs_filter)
            .field("aprs_bbox", &self.aprs_bbox)
            .field("aprs_app_name", &self.aprs_app_name)
            .field("aprs_app_version", &self.aprs_app_version)
            .field("aprs_read_timeout", &self.aprs_read_timeout)
            .field("aprs_max_reconnect", &self.aprs_max_reconnect)
            .field("aprs_reconnect_base", &self.aprs_reconnect_base)
            .field("aprs_heartbeat_interval", &self.aprs_heartbeat_interval)
            .field("aprs_stable_session", &self.aprs_stable_session)
            .field("aprs_retention_hours", &self.aprs_retention_hours)
            .field("aprs_once", &self.aprs_once)
            .field("aprs_batch_size", &self.aprs_batch_size)
            .field("aprs_flush_interval", &self.aprs_flush_interval)
            .field("aprs_max_packet_age_secs", &self.aprs_max_packet_age_secs)
            .field("meshtastic_enabled", &self.meshtastic_enabled)
            .field("meshtastic_interval", &self.meshtastic_interval)
            .field("meshtastic_max_bytes", &self.meshtastic_max_bytes)
            .field(
                "meshtastic_url",
                &crate::redact::redacted_url(&self.meshtastic_url),
            )
            .field("meshcore_enabled", &self.meshcore_enabled)
            .field("meshcore_interval", &self.meshcore_interval)
            .field("meshcore_max_bytes", &self.meshcore_max_bytes)
            .field(
                "meshcore_url",
                &crate::redact::redacted_url(&self.meshcore_url),
            )
            .field(
                "mesh_position_retention_days",
                &self.mesh_position_retention_days,
            )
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
        let brandmeister_url = non_empty(lookup("LIVE_BRANDMEISTER_URL"))
            .unwrap_or_else(|| DEFAULT_BRANDMEISTER_URL.to_string());
        validate_http_url(&brandmeister_url, "LIVE_BRANDMEISTER_URL")?;
        let fm_poland_interval = parse_duration(
            lookup("LIVE_FM_POLAND_INTERVAL_SECS"),
            "LIVE_FM_POLAND_INTERVAL_SECS",
            DEFAULT_FM_POLAND_INTERVAL_SECS,
            DEFAULT_FM_POLAND_INTERVAL_SECS,
        )?;
        let fm_poland_url = non_empty(lookup("LIVE_FM_POLAND_URL"))
            .unwrap_or_else(|| DEFAULT_FM_POLAND_URL.to_string());
        let fm_poland_allow_insecure_http = parse_bool(
            lookup("FM_POLAND_ALLOW_INSECURE_HTTP"),
            "FM_POLAND_ALLOW_INSECURE_HTTP",
        )?
        .unwrap_or(false);
        validate_fm_poland_url(&fm_poland_url, fm_poland_allow_insecure_http)?;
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
        let websdr_import_bbox = match non_empty(lookup("WEBSDR_IMPORT_BBOX")) {
            Some(raw) => Bbox::parse_named(&raw, "WEBSDR_IMPORT_BBOX")?,
            None => DEFAULT_WEBSDR_IMPORT_BBOX,
        };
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
        let sondehub_presigned_url = non_empty(lookup("SONDEHUB_PRESIGNED_URL"))
            .unwrap_or_else(|| DEFAULT_SONDEHUB_PRESIGNED_URL.to_string());
        validate_http_url(&sondehub_presigned_url, "SONDEHUB_PRESIGNED_URL")?;
        let aprs_enabled = parse_bool(lookup("APRS_ENABLED"), "APRS_ENABLED")?.unwrap_or(false);
        let aprs_server =
            non_empty(lookup("APRS_SERVER")).unwrap_or_else(|| DEFAULT_APRS_SERVER.to_string());
        let aprs_fallback_server = non_empty(lookup("APRS_FALLBACK_SERVER"))
            .unwrap_or_else(|| DEFAULT_APRS_FALLBACK_SERVER.to_string());
        let aprs_port =
            parse_env::<u16>(lookup("APRS_PORT"), "APRS_PORT")?.unwrap_or(DEFAULT_APRS_PORT);
        let aprs_callsign = non_empty(lookup("APRS_CALLSIGN")).unwrap_or_default();
        let aprs_passcode = non_empty(lookup("APRS_PASSCODE")).unwrap_or_else(|| "-1".to_string());
        let aprs_filter =
            non_empty(lookup("APRS_FILTER")).unwrap_or_else(|| DEFAULT_APRS_FILTER.to_string());
        let aprs_bbox = match non_empty(lookup("APRS_BBOX")) {
            Some(raw) => Bbox::parse_named(&raw, "APRS_BBOX")?,
            None => DEFAULT_APRS_BBOX,
        };
        let aprs_app_name =
            non_empty(lookup("APRS_APP_NAME")).unwrap_or_else(|| DEFAULT_APRS_APP_NAME.to_string());
        let aprs_app_version = non_empty(lookup("APRS_APP_VERSION"))
            .unwrap_or_else(|| DEFAULT_APRS_APP_VERSION.to_string());
        let aprs_read_timeout = parse_duration(
            lookup("APRS_READ_TIMEOUT_SECS"),
            "APRS_READ_TIMEOUT_SECS",
            DEFAULT_APRS_READ_TIMEOUT_SECS,
            1,
        )?;
        let aprs_max_reconnect = parse_duration(
            lookup("APRS_MAX_RECONNECT_SECS"),
            "APRS_MAX_RECONNECT_SECS",
            DEFAULT_APRS_MAX_RECONNECT_SECS,
            1,
        )?;
        let aprs_reconnect_base = parse_millis(
            lookup("APRS_RECONNECT_BASE_MS"),
            "APRS_RECONNECT_BASE_MS",
            DEFAULT_APRS_RECONNECT_BASE_MS,
        )?;
        let aprs_heartbeat_interval = parse_duration(
            lookup("APRS_HEARTBEAT_SECS"),
            "APRS_HEARTBEAT_SECS",
            DEFAULT_APRS_HEARTBEAT_SECS,
            1,
        )?;
        let aprs_stable_session = parse_duration(
            lookup("APRS_STABLE_SECS"),
            "APRS_STABLE_SECS",
            DEFAULT_APRS_STABLE_SECS,
            1,
        )?;
        let aprs_retention_hours =
            parse_env::<u64>(lookup("APRS_RETENTION_HOURS"), "APRS_RETENTION_HOURS")?
                .unwrap_or(DEFAULT_APRS_RETENTION_HOURS)
                .clamp(24, 48) as i64;
        let aprs_once = parse_duration(
            lookup("APRS_ONCE_SECS"),
            "APRS_ONCE_SECS",
            DEFAULT_APRS_ONCE_SECS,
            1,
        )?;
        let aprs_batch_size = parse_env::<usize>(lookup("APRS_BATCH_SIZE"), "APRS_BATCH_SIZE")?
            .unwrap_or(DEFAULT_APRS_BATCH_SIZE)
            .clamp(1, 1000);
        let aprs_flush_interval = parse_duration(
            lookup("APRS_FLUSH_INTERVAL_SECS"),
            "APRS_FLUSH_INTERVAL_SECS",
            DEFAULT_APRS_FLUSH_INTERVAL_SECS,
            1,
        )?;
        let aprs_max_packet_age_secs = parse_env::<u64>(
            lookup("APRS_MAX_PACKET_AGE_SECS"),
            "APRS_MAX_PACKET_AGE_SECS",
        )?
        .unwrap_or(DEFAULT_APRS_MAX_PACKET_AGE_SECS)
        .max(60);
        let meshtastic_enabled =
            parse_bool(lookup("LIVE_MESHTASTIC_ENABLED"), "LIVE_MESHTASTIC_ENABLED")?
                .unwrap_or(true);
        let meshtastic_interval = parse_duration(
            lookup("LIVE_MESHTASTIC_INTERVAL_SECS"),
            "LIVE_MESHTASTIC_INTERVAL_SECS",
            DEFAULT_MESHTASTIC_INTERVAL_SECS,
            60,
        )?;
        let meshtastic_max_bytes = parse_min_u64(
            lookup("LIVE_MESHTASTIC_MAX_BYTES"),
            "LIVE_MESHTASTIC_MAX_BYTES",
            DEFAULT_MESHTASTIC_MAX_BYTES,
            4 * 1024 * 1024,
        )?;
        let meshtastic_url = non_empty(lookup("LIVE_MESHTASTIC_URL"))
            .unwrap_or_else(|| DEFAULT_MESHTASTIC_URL.to_string());
        let meshcore_enabled =
            parse_bool(lookup("LIVE_MESHCORE_ENABLED"), "LIVE_MESHCORE_ENABLED")?.unwrap_or(false);
        let meshcore_interval = parse_duration(
            lookup("LIVE_MESHCORE_INTERVAL_SECS"),
            "LIVE_MESHCORE_INTERVAL_SECS",
            DEFAULT_MESHCORE_INTERVAL_SECS,
            300,
        )?;
        let meshcore_max_bytes = parse_min_u64(
            lookup("LIVE_MESHCORE_MAX_BYTES"),
            "LIVE_MESHCORE_MAX_BYTES",
            DEFAULT_MESHCORE_MAX_BYTES,
            64 * 1024 * 1024,
        )?;
        let meshcore_url = non_empty(lookup("LIVE_MESHCORE_URL"))
            .unwrap_or_else(|| DEFAULT_MESHCORE_URL.to_string());
        let mesh_position_retention_days = parse_min_u64(
            lookup("LIVE_MESH_POSITION_RETENTION_DAYS"),
            "LIVE_MESH_POSITION_RETENTION_DAYS",
            DEFAULT_MESH_POSITION_RETENTION_DAYS,
            7,
        )?;
        let mesh_position_retention_days =
            i64::try_from(mesh_position_retention_days).unwrap_or(i64::MAX);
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
            brandmeister_url,
            fm_poland_interval,
            fm_poland_url,
            fm_poland_allow_insecure_http,
            web_sdr_interval,
            web_sdr_timeout,
            websdr_allow_private,
            websdr_import_bbox,
            sondehub_enabled,
            sondehub_bbox,
            sondehub_topic,
            sondehub_max_reconnect,
            sondehub_once,
            sondehub_presigned_url,
            aprs_enabled,
            aprs_server,
            aprs_fallback_server,
            aprs_port,
            aprs_callsign,
            aprs_passcode,
            aprs_filter,
            aprs_bbox,
            aprs_app_name,
            aprs_app_version,
            aprs_read_timeout,
            aprs_max_reconnect,
            aprs_reconnect_base,
            aprs_heartbeat_interval,
            aprs_stable_session,
            aprs_retention_hours,
            aprs_once,
            aprs_batch_size,
            aprs_flush_interval,
            aprs_max_packet_age_secs,
            meshtastic_enabled,
            meshtastic_interval,
            meshtastic_max_bytes,
            meshtastic_url,
            meshcore_enabled,
            meshcore_interval,
            meshcore_max_bytes,
            meshcore_url,
            mesh_position_retention_days,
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

        if self.aprs_enabled {
            anyhow::ensure!(
                !self.aprs_callsign.is_empty(),
                "APRS_CALLSIGN is required when APRS_ENABLED=true"
            );
            anyhow::ensure!(
                !self.aprs_callsign.eq_ignore_ascii_case("N0CALL")
                    && !self
                        .aprs_callsign
                        .to_ascii_uppercase()
                        .starts_with("N0CALL-"),
                "APRS_CALLSIGN must be a licensed sponsor callsign, not N0CALL"
            );
            anyhow::ensure!(
                !self.aprs_callsign.contains(['\r', '\n']),
                "APRS_CALLSIGN must not contain a newline"
            );
            anyhow::ensure!(
                !self.aprs_filter.contains(['\r', '\n']),
                "APRS_FILTER must be a single line"
            );
            anyhow::ensure!(
                self.aprs_port == DEFAULT_APRS_PORT,
                "APRS_PORT must be 14580 (the filtered, receive-only port)"
            );
            anyhow::ensure!(
                self.aprs_passcode == "-1",
                "APRS_PASSCODE must be -1; the platform is receive-only"
            );
            for forbidden in ["t/poiw", "t/poimqstuw", "r/0/0/20000"] {
                anyhow::ensure!(
                    !self.aprs_filter.contains(forbidden),
                    "APRS_FILTER must not request a near-full APRS-IS feed"
                );
            }
        }

        Ok(())
    }
}

fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Validate an HTTP(S) endpoint configured by the operator without echoing
/// credentials or query strings in errors.
fn validate_http_url(raw: &str, key: &str) -> anyhow::Result<()> {
    let parsed = url::Url::parse(raw.trim())
        .with_context(|| format!("{key} must be a valid http:// or https:// URL"))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("{key} must not include a username or password");
    }
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        _ => bail!("{key} must use http:// or https://"),
    }
}

/// Require HTTPS for FM Poland unless the operator explicitly opts into plain
/// HTTP for an upstream that does not serve TLS. The explicit opt-in logs one
/// warning per process so every poll does not repeat the startup diagnostic.
pub fn validate_fm_poland_url(raw: &str, allow_insecure_http: bool) -> anyhow::Result<()> {
    static INSECURE_HTTP_WARNING: Once = Once::new();
    let parsed = url::Url::parse(raw.trim())
        .with_context(|| "LIVE_FM_POLAND_URL must be a valid http:// or https:// URL")?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("LIVE_FM_POLAND_URL must not include a username or password");
    }
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if allow_insecure_http => {
            INSECURE_HTTP_WARNING.call_once(|| {
                tracing::warn!(
                    url = %crate::redact::redacted_url(raw.trim()),
                    "FM_POLAND_ALLOW_INSECURE_HTTP=true: polling FM Poland over plain HTTP"
                );
            });
            Ok(())
        }
        "http" => bail!(
            "LIVE_FM_POLAND_URL uses http://; prefer https:// or set \
             FM_POLAND_ALLOW_INSECURE_HTTP=true only if upstream does not support HTTPS"
        ),
        _ => bail!("LIVE_FM_POLAND_URL must use http:// or https://"),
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

fn parse_millis(raw: Option<String>, key: &str, default_ms: u64) -> anyhow::Result<Duration> {
    let millis = parse_env::<u64>(raw, key)?.unwrap_or(default_ms);
    if millis == 0 {
        bail!("{key} must be at least 1 millisecond");
    }
    Ok(Duration::from_millis(millis))
}

fn parse_min_u64(raw: Option<String>, key: &str, default: u64, min: u64) -> anyhow::Result<u64> {
    let value = parse_env::<u64>(raw, key)?.unwrap_or(default);
    if value < min {
        bail!("{key} must be at least {min}");
    }
    Ok(value)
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
        assert!(!config.aprs_enabled);
        assert_eq!(config.aprs_server, "poland.aprs2.net");
        assert_eq!(config.aprs_port, 14580);
        assert_eq!(config.aprs_callsign, "");
        assert_eq!(config.aprs_passcode, "-1");
        assert_eq!(config.aprs_filter, "a/55.2/13.8/48.8/24.8");
        assert_eq!(config.aprs_bbox, DEFAULT_APRS_BBOX);
        assert_eq!(config.aprs_read_timeout, Duration::from_secs(90));
        assert_eq!(config.aprs_reconnect_base, Duration::from_millis(1_000));
        assert_eq!(config.aprs_heartbeat_interval, Duration::from_secs(60));
        assert_eq!(config.aprs_stable_session, Duration::from_secs(60));
        assert_eq!(config.aprs_retention_hours, 36);
        assert_eq!(config.websdr_import_bbox, DEFAULT_WEBSDR_IMPORT_BBOX);
        assert!(config.meshtastic_enabled);
        assert_eq!(config.meshtastic_interval, Duration::from_secs(120));
        assert_eq!(config.meshtastic_max_bytes, 16 * 1024 * 1024);
        assert_eq!(config.meshtastic_url, DEFAULT_MESHTASTIC_URL);
        assert!(!config.meshcore_enabled);
        assert_eq!(config.meshcore_interval, Duration::from_secs(900));
        assert_eq!(config.meshcore_max_bytes, 64 * 1024 * 1024);
        assert_eq!(config.meshcore_url, DEFAULT_MESHCORE_URL);
        assert_eq!(config.mesh_position_retention_days, 30);
    }

    #[test]
    fn mesh_intervals_and_body_caps_enforce_the_source_minimums() {
        for (key, value) in [
            ("LIVE_MESHTASTIC_INTERVAL_SECS", "59"),
            ("LIVE_MESHCORE_INTERVAL_SECS", "299"),
            ("LIVE_MESHTASTIC_MAX_BYTES", "1024"),
            ("LIVE_MESHCORE_MAX_BYTES", "1024"),
            ("LIVE_MESHCORE_MAX_BYTES", "60000000"),
            ("LIVE_MESH_POSITION_RETENTION_DAYS", "6"),
        ] {
            let error = Config::from_lookup(lookup_from(&[(key, value)]))
                .expect_err("unsafe mesh config must be rejected");
            assert!(error.to_string().contains(key), "{key}: {error}");
        }
    }

    #[test]
    fn meshcore_is_disabled_by_default_and_meshtastic_is_not() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert!(config.meshtastic_enabled);
        assert!(!config.meshcore_enabled);

        let explicit = Config::from_lookup(lookup_from(&[
            ("LIVE_MESHTASTIC_ENABLED", "false"),
            ("LIVE_MESHCORE_ENABLED", "true"),
        ]))
        .expect("explicit flags");
        assert!(!explicit.meshtastic_enabled);
        assert!(explicit.meshcore_enabled);
    }

    #[test]
    fn fm_poland_prefers_https_and_requires_explicit_http_opt_in() {
        let default = Config::from_lookup(|_| None).expect("default config");
        assert!(
            default.fm_poland_url.starts_with("https://"),
            "FM Poland must prefer HTTPS by default: {}",
            default.fm_poland_url
        );
        assert!(!default.fm_poland_allow_insecure_http);

        let error = Config::from_lookup(lookup_from(&[(
            "LIVE_FM_POLAND_URL",
            "http://reflector.fm-poland.pl/api/",
        )]))
        .expect_err("plain http:// must be rejected unless explicitly opted in");
        assert!(
            error.to_string().contains("FM_POLAND_ALLOW_INSECURE_HTTP"),
            "unexpected error: {error}"
        );

        let opted_in = Config::from_lookup(lookup_from(&[
            ("LIVE_FM_POLAND_URL", "http://reflector.fm-poland.pl/api/"),
            ("FM_POLAND_ALLOW_INSECURE_HTTP", "true"),
        ]))
        .expect("explicit http opt-in");
        assert!(opted_in.fm_poland_allow_insecure_http);
        assert_eq!(opted_in.fm_poland_url, "http://reflector.fm-poland.pl/api/");

        let https = Config::from_lookup(lookup_from(&[(
            "LIVE_FM_POLAND_URL",
            "https://reflector.fm-poland.pl/api/",
        )]))
        .expect("https endpoint");
        assert_eq!(https.fm_poland_url, "https://reflector.fm-poland.pl/api/");

        let invalid = Config::from_lookup(lookup_from(&[
            ("LIVE_FM_POLAND_URL", "http://reflector.fm-poland.pl/api/"),
            ("FM_POLAND_ALLOW_INSECURE_HTTP", "maybe"),
        ]))
        .expect_err("invalid opt-in boolean");
        assert!(
            invalid
                .to_string()
                .contains("FM_POLAND_ALLOW_INSECURE_HTTP"),
            "unexpected error: {invalid}"
        );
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
    fn debug_redacts_endpoint_urls_and_query_tokens() {
        let config = Config::from_lookup(lookup_from(&[
            (
                "LIVE_BRANDMEISTER_URL",
                "https://api.brandmeister.example/v2/device?repeater=true&token=bm-secret",
            ),
            (
                "LIVE_FM_POLAND_URL",
                "https://reflector.fm-poland.example/api/?token=fm-secret",
            ),
            (
                "SONDEHUB_PRESIGNED_URL",
                "https://api.sondehub.example/sondes/websocket?token=sh-secret",
            ),
        ]))
        .expect("config");

        let debug = format!("{config:?}");
        for secret in [
            "bm-secret",
            "fm-secret",
            "sh-secret",
            "repeater=true",
            "token=",
        ] {
            assert!(!debug.contains(secret), "Debug leaked {secret}: {debug}");
        }
        assert!(
            debug.contains("https://api.brandmeister.example/v2/device"),
            "{debug}"
        );
        assert!(
            debug.contains("https://reflector.fm-poland.example/api/"),
            "{debug}"
        );
        assert!(
            debug.contains("https://api.sondehub.example/sondes/websocket"),
            "{debug}"
        );
    }

    #[test]
    fn aprs_is_disabled_by_default_and_requires_a_sponsor_callsign() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        config
            .validate_for_environment()
            .expect("disabled APRS needs no callsign");

        let enabled_without_callsign =
            Config::from_lookup(lookup_from(&[("APRS_ENABLED", "true")])).expect("config parses");
        let error = enabled_without_callsign
            .validate_for_environment()
            .expect_err("APRS_CALLSIGN is required");
        assert!(error.to_string().contains("APRS_CALLSIGN"), "{error}");

        let n0call = Config::from_lookup(lookup_from(&[
            ("APRS_ENABLED", "true"),
            ("APRS_CALLSIGN", "N0CALL"),
        ]))
        .expect("config parses");
        let error = n0call
            .validate_for_environment()
            .expect_err("N0CALL must be rejected");
        assert!(error.to_string().contains("licensed sponsor"), "{error}");

        let valid = Config::from_lookup(lookup_from(&[
            ("APRS_ENABLED", "true"),
            ("APRS_CALLSIGN", "SP5ABC"),
        ]))
        .expect("config parses");
        valid
            .validate_for_environment()
            .expect("a licensed sponsor callsign is valid");
    }

    #[test]
    fn aprs_rejects_the_full_feed_and_a_real_passcode() {
        for (key, value, expected) in [
            ("APRS_PORT", "10152", "APRS_PORT"),
            ("APRS_PASSCODE", "12345", "APRS_PASSCODE"),
            ("APRS_FILTER", "t/poiw", "APRS_FILTER"),
        ] {
            let config = Config::from_lookup(lookup_from(&[
                ("APRS_ENABLED", "true"),
                ("APRS_CALLSIGN", "SP5ABC"),
                (key, value),
            ]))
            .expect("config parses");
            let error = config
                .validate_for_environment()
                .expect_err("unsafe APRS config must be rejected");
            assert!(error.to_string().contains(expected), "{key}: {error}");
        }
    }

    #[test]
    fn aprs_retention_is_clamped_to_the_documented_window() {
        let low =
            Config::from_lookup(lookup_from(&[("APRS_RETENTION_HOURS", "1")])).expect("config");
        assert_eq!(low.aprs_retention_hours, 24);
        let high =
            Config::from_lookup(lookup_from(&[("APRS_RETENTION_HOURS", "999")])).expect("config");
        assert_eq!(high.aprs_retention_hours, 48);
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
