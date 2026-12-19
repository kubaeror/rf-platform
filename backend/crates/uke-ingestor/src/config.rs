//! Ingestor configuration read from the environment.
//!
//! [`Config::from_lookup`] accepts an arbitrary lookup function so tests can
//! build configuration without mutating the process environment.

use std::fmt::{self, Display, Formatter};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use chrono::NaiveDate;

use crate::error::{IngestError, Result};
use crate::pdf::PdfLimits;

/// Default `INGEST_USER_AGENT`.
pub const DEFAULT_USER_AGENT: &str = "rf-platform-uke-ingestor/0.1";
/// Default `INGEST_HTTP_TIMEOUT_SECS`.
pub const DEFAULT_HTTP_TIMEOUT_SECS: u64 = 60;
/// Default `INGEST_MAX_RETRIES`.
pub const DEFAULT_MAX_RETRIES: u32 = 3;
/// Default `INGEST_CUTOFF`.
pub const DEFAULT_CUTOFF: &str = "2026-01-01";
/// Default `INGEST_MAX_DOWNLOAD_BYTES` (256 MiB).
pub const DEFAULT_MAX_DOWNLOAD_BYTES: u64 = 268_435_456;
/// Default `INGEST_MAX_UNCOMPRESSED_BYTES` (512 MiB).
pub const DEFAULT_MAX_UNCOMPRESSED_BYTES: u64 = 536_870_912;
/// Default `INGEST_MAX_PDF_BYTES` (64 MiB).
pub const DEFAULT_MAX_PDF_BYTES: u64 = 67_108_864;
/// Default `INGEST_MAX_PDF_OUTPUT_BYTES` (32 MiB).
pub const DEFAULT_MAX_PDF_OUTPUT_BYTES: u64 = 33_554_432;
/// Default `INGEST_PDF_TIMEOUT_SECS`.
pub const DEFAULT_PDF_TIMEOUT_SECS: u64 = 60;

/// Runtime configuration for the ingestor.
///
/// Connection settings are optional so commands that do not touch external
/// services (`sources`) and dry runs can start without a database or object
/// store. Commands that need them return [`IngestError::Config`] when they
/// are missing.
#[derive(Clone)]
pub struct Config {
    /// PostgreSQL connection string (`DATABASE_URL`).
    pub database_url: Option<String>,
    /// S3-compatible endpoint (`S3_ENDPOINT`).
    pub s3_endpoint: Option<String>,
    /// S3 region (`S3_REGION`).
    pub s3_region: Option<String>,
    /// S3 access key (`S3_ACCESS_KEY`).
    pub s3_access_key: Option<String>,
    /// S3 secret key (`S3_SECRET_KEY`).
    pub s3_secret_key: Option<String>,
    /// Raw archive bucket (`S3_BUCKET`).
    pub s3_bucket: Option<String>,
    /// User agent sent with every request (`INGEST_USER_AGENT`).
    pub user_agent: String,
    /// Per-request HTTP timeout (`INGEST_HTTP_TIMEOUT_SECS`).
    pub http_timeout: Duration,
    /// Number of retries for transient HTTP failures (`INGEST_MAX_RETRIES`).
    pub max_retries: u32,
    /// Earliest snapshot date to ingest (`INGEST_CUTOFF`).
    pub cutoff: NaiveDate,
    /// Scratch directory for downloads and extraction (`INGEST_TEMP_DIR`).
    pub temp_dir: PathBuf,
    /// Optional override for the dane.gov.pl API base (`INGEST_DANE_API_BASE`).
    pub dane_api_base: Option<String>,
    /// Optional override for the UKE BIP page URL (`INGEST_UKE_BIP_PAGE_URL`).
    pub uke_bip_page_url: Option<String>,
    /// Optional override for the PLK index URL (`INGEST_PLK_PAGE_URL`).
    pub plk_page_url: Option<String>,
    /// Maximum size of one downloaded payload (`INGEST_MAX_DOWNLOAD_BYTES`).
    pub max_download_bytes: u64,
    /// Maximum combined uncompressed size of ZIP entries
    /// (`INGEST_MAX_UNCOMPRESSED_BYTES`).
    pub max_uncompressed_bytes: u64,
    /// Maximum PDF input size (`INGEST_MAX_PDF_BYTES`).
    pub max_pdf_bytes: u64,
    /// Maximum PDF text output size (`INGEST_MAX_PDF_OUTPUT_BYTES`).
    pub max_pdf_output_bytes: u64,
    /// Timeout for one `pdftotext` invocation (`INGEST_PDF_TIMEOUT_SECS`).
    pub pdf_timeout: Duration,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field(
                "database_url",
                &self.database_url.as_ref().map(|_| "<redacted>"),
            )
            .field("s3_endpoint", &self.s3_endpoint)
            .field("s3_region", &self.s3_region)
            .field(
                "s3_access_key",
                &self.s3_access_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "s3_secret_key",
                &self.s3_secret_key.as_ref().map(|_| "<redacted>"),
            )
            .field("s3_bucket", &self.s3_bucket)
            .field("user_agent", &self.user_agent)
            .field("http_timeout", &self.http_timeout)
            .field("max_retries", &self.max_retries)
            .field("cutoff", &self.cutoff)
            .field("temp_dir", &self.temp_dir)
            .field("dane_api_base", &self.dane_api_base)
            .field("uke_bip_page_url", &self.uke_bip_page_url)
            .field("plk_page_url", &self.plk_page_url)
            .field("max_download_bytes", &self.max_download_bytes)
            .field("max_uncompressed_bytes", &self.max_uncompressed_bytes)
            .field("max_pdf_bytes", &self.max_pdf_bytes)
            .field("max_pdf_output_bytes", &self.max_pdf_output_bytes)
            .field("pdf_timeout", &self.pdf_timeout)
            .finish()
    }
}

impl Config {
    /// Build a configuration from the process environment.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Build a configuration from a caller-provided lookup function.
    ///
    /// `lookup` is called once per known key and may return `None` when the
    /// key is unset. Missing optional keys fall back to their defaults.
    pub fn from_lookup<F>(lookup: F) -> Result<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        let user_agent = non_empty(lookup("INGEST_USER_AGENT"))
            .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
        let http_timeout_secs = parse_env::<u64>(
            lookup("INGEST_HTTP_TIMEOUT_SECS"),
            "INGEST_HTTP_TIMEOUT_SECS",
        )?
        .unwrap_or(DEFAULT_HTTP_TIMEOUT_SECS);
        let max_retries = parse_env::<u32>(lookup("INGEST_MAX_RETRIES"), "INGEST_MAX_RETRIES")?
            .unwrap_or(DEFAULT_MAX_RETRIES);
        let cutoff = parse_env::<NaiveDate>(lookup("INGEST_CUTOFF"), "INGEST_CUTOFF")?
            .unwrap_or_else(default_cutoff);
        let temp_dir = non_empty(lookup("INGEST_TEMP_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("uke-ingestor"));
        let max_download_bytes = parse_env::<u64>(
            lookup("INGEST_MAX_DOWNLOAD_BYTES"),
            "INGEST_MAX_DOWNLOAD_BYTES",
        )?
        .unwrap_or(DEFAULT_MAX_DOWNLOAD_BYTES);
        let max_uncompressed_bytes = parse_env::<u64>(
            lookup("INGEST_MAX_UNCOMPRESSED_BYTES"),
            "INGEST_MAX_UNCOMPRESSED_BYTES",
        )?
        .unwrap_or(DEFAULT_MAX_UNCOMPRESSED_BYTES);
        let max_pdf_bytes =
            parse_env::<u64>(lookup("INGEST_MAX_PDF_BYTES"), "INGEST_MAX_PDF_BYTES")?
                .unwrap_or(DEFAULT_MAX_PDF_BYTES);
        let max_pdf_output_bytes = parse_env::<u64>(
            lookup("INGEST_MAX_PDF_OUTPUT_BYTES"),
            "INGEST_MAX_PDF_OUTPUT_BYTES",
        )?
        .unwrap_or(DEFAULT_MAX_PDF_OUTPUT_BYTES);
        let pdf_timeout_secs =
            parse_env::<u64>(lookup("INGEST_PDF_TIMEOUT_SECS"), "INGEST_PDF_TIMEOUT_SECS")?
                .unwrap_or(DEFAULT_PDF_TIMEOUT_SECS);
        if pdf_timeout_secs == 0 {
            return Err(IngestError::Config(
                "INGEST_PDF_TIMEOUT_SECS must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            database_url: non_empty(lookup("DATABASE_URL")),
            s3_endpoint: non_empty(lookup("S3_ENDPOINT")),
            s3_region: non_empty(lookup("S3_REGION")),
            s3_access_key: non_empty(lookup("S3_ACCESS_KEY")),
            s3_secret_key: non_empty(lookup("S3_SECRET_KEY")),
            s3_bucket: non_empty(lookup("S3_BUCKET")),
            user_agent,
            http_timeout: Duration::from_secs(http_timeout_secs),
            max_retries,
            cutoff,
            temp_dir,
            dane_api_base: non_empty(lookup("INGEST_DANE_API_BASE")),
            uke_bip_page_url: non_empty(lookup("INGEST_UKE_BIP_PAGE_URL")),
            plk_page_url: non_empty(lookup("INGEST_PLK_PAGE_URL")),
            max_download_bytes,
            max_uncompressed_bytes,
            max_pdf_bytes,
            max_pdf_output_bytes,
            pdf_timeout: Duration::from_secs(pdf_timeout_secs),
        })
    }

    /// Builds the PDF extraction limits from this configuration.
    ///
    /// Sources call this instead of mapping the individual fields, so every
    /// parser uses the same limits.
    pub fn pdf_limits(&self) -> PdfLimits {
        PdfLimits {
            max_input_bytes: self.max_pdf_bytes,
            max_output_bytes: self.max_pdf_output_bytes,
            timeout: self.pdf_timeout,
            temp_dir: self.temp_dir.clone(),
        }
    }
}

fn default_cutoff() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).expect("2026-01-01 is a valid date")
}

fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_env<T>(raw: Option<String>, key: &str) -> Result<Option<T>>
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
        .map_err(|error| IngestError::Config(format!("{key} has invalid value {raw:?}: {error}")))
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
    fn applies_defaults() {
        let config = Config::from_lookup(lookup_from(&[])).unwrap();
        assert_eq!(config.user_agent, DEFAULT_USER_AGENT);
        assert_eq!(config.http_timeout, Duration::from_secs(60));
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.cutoff, default_cutoff());
        assert_eq!(config.temp_dir, std::env::temp_dir().join("uke-ingestor"));
        assert!(config.database_url.is_none());
        assert!(config.s3_bucket.is_none());
    }

    #[test]
    fn reads_overrides() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://example/db"),
            ("S3_ENDPOINT", "http://localhost:8333"),
            ("S3_REGION", "us-east-1"),
            ("S3_ACCESS_KEY", "key"),
            ("S3_SECRET_KEY", "secret"),
            ("S3_BUCKET", "rf-raw"),
            ("INGEST_USER_AGENT", "test-agent/1.0"),
            ("INGEST_HTTP_TIMEOUT_SECS", "5"),
            ("INGEST_MAX_RETRIES", "7"),
            ("INGEST_CUTOFF", "2026-02-03"),
            ("INGEST_TEMP_DIR", "/tmp/ingest"),
        ]))
        .unwrap();
        assert_eq!(
            config.database_url.as_deref(),
            Some("postgres://example/db")
        );
        assert_eq!(config.s3_endpoint.as_deref(), Some("http://localhost:8333"));
        assert_eq!(config.s3_region.as_deref(), Some("us-east-1"));
        assert_eq!(config.s3_access_key.as_deref(), Some("key"));
        assert_eq!(config.s3_secret_key.as_deref(), Some("secret"));
        assert_eq!(config.s3_bucket.as_deref(), Some("rf-raw"));
        assert_eq!(config.user_agent, "test-agent/1.0");
        assert_eq!(config.http_timeout, Duration::from_secs(5));
        assert_eq!(config.max_retries, 7);
        assert_eq!(config.cutoff, NaiveDate::from_ymd_opt(2026, 2, 3).unwrap());
        assert_eq!(config.temp_dir, PathBuf::from("/tmp/ingest"));
    }

    #[test]
    fn config_parses_ingest_limits() {
        let defaults = Config::from_lookup(lookup_from(&[])).unwrap();
        assert_eq!(defaults.max_download_bytes, 268435456);
        assert_eq!(defaults.max_uncompressed_bytes, 536870912);
        assert_eq!(defaults.max_pdf_bytes, 67108864);
        assert_eq!(defaults.max_pdf_output_bytes, 33554432);
        assert_eq!(defaults.pdf_timeout, Duration::from_secs(60));

        let limits = Config::from_lookup(lookup_from(&[
            ("INGEST_MAX_DOWNLOAD_BYTES", "1024"),
            ("INGEST_MAX_UNCOMPRESSED_BYTES", "2048"),
            ("INGEST_MAX_PDF_BYTES", "4096"),
            ("INGEST_MAX_PDF_OUTPUT_BYTES", "8192"),
            ("INGEST_PDF_TIMEOUT_SECS", "15"),
        ]))
        .unwrap();
        assert_eq!(limits.max_download_bytes, 1024);
        assert_eq!(limits.max_uncompressed_bytes, 2048);
        assert_eq!(limits.max_pdf_bytes, 4096);
        assert_eq!(limits.max_pdf_output_bytes, 8192);
        assert_eq!(limits.pdf_timeout, Duration::from_secs(15));

        let pdf_limits = limits.pdf_limits();
        assert_eq!(pdf_limits.max_input_bytes, 4096);
        assert_eq!(pdf_limits.max_output_bytes, 8192);
        assert_eq!(pdf_limits.timeout, Duration::from_secs(15));

        let with_temp_dir =
            Config::from_lookup(lookup_from(&[("INGEST_TEMP_DIR", "/var/tmp/ingest")])).unwrap();
        assert_eq!(
            with_temp_dir.pdf_limits().temp_dir,
            PathBuf::from("/var/tmp/ingest")
        );
    }

    #[test]
    fn rejects_zero_pdf_timeout() {
        let error = Config::from_lookup(lookup_from(&[("INGEST_PDF_TIMEOUT_SECS", "0")]))
            .expect_err("a zero pdftotext timeout must be rejected");

        assert!(
            matches!(error, IngestError::Config(message) if message.contains("INGEST_PDF_TIMEOUT_SECS") && message.contains("greater than zero"))
        );
    }

    #[test]
    fn rejects_invalid_numbers_and_dates() {
        let error =
            Config::from_lookup(lookup_from(&[("INGEST_MAX_RETRIES", "many")])).unwrap_err();
        assert!(
            matches!(error, IngestError::Config(message) if message.contains("INGEST_MAX_RETRIES"))
        );

        let error =
            Config::from_lookup(lookup_from(&[("INGEST_CUTOFF", "01-01-2026")])).unwrap_err();
        assert!(matches!(error, IngestError::Config(message) if message.contains("INGEST_CUTOFF")));
    }

    #[test]
    fn blank_values_fall_back_to_defaults() {
        let config = Config::from_lookup(lookup_from(&[
            ("DATABASE_URL", "  "),
            ("INGEST_USER_AGENT", ""),
            ("INGEST_MAX_RETRIES", " "),
        ]))
        .unwrap();
        assert!(config.database_url.is_none());
        assert_eq!(config.user_agent, DEFAULT_USER_AGENT);
        assert_eq!(config.max_retries, DEFAULT_MAX_RETRIES);
    }

    #[test]
    fn blank_s3_settings_become_none() {
        let config = Config::from_lookup(lookup_from(&[
            ("S3_ENDPOINT", "  "),
            ("S3_REGION", ""),
            ("S3_ACCESS_KEY", "\t"),
            ("S3_SECRET_KEY", "   "),
            ("S3_BUCKET", "\n"),
        ]))
        .unwrap();

        assert!(config.s3_endpoint.is_none());
        assert!(config.s3_region.is_none());
        assert!(config.s3_access_key.is_none());
        assert!(config.s3_secret_key.is_none());
        assert!(config.s3_bucket.is_none());
    }

    #[test]
    fn debug_redacts_connection_and_s3_secrets() {
        let config = Config::from_lookup(lookup_from(&[
            (
                "DATABASE_URL",
                "postgres://db-user:db-password@localhost/rf",
            ),
            ("S3_ACCESS_KEY", "access-secret"),
            ("S3_SECRET_KEY", "secret-secret"),
        ]))
        .unwrap();

        let debug = format!("{config:?}");

        assert!(debug.contains("<redacted>"));
        for secret in ["db-password", "access-secret", "secret-secret"] {
            assert!(!debug.contains(secret), "Debug output exposed {secret}");
        }
    }
}
