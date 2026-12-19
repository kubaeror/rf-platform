//! Public data-source catalog read query.
//!
//! The About page lists every curated source with its licence, attribution,
//! safe terms URL, enablement, licence status, consent requirement, freshness
//! tier, and last successful sync. This is catalog metadata only: it never
//! selects `api_key_env`, `bulk_source_url`, `privacy_review`,
//! `consent_reference`, `consent_date`, `confidence`, `refresh_interval_secs`,
//! `daily_budget`, or `auth_mode`, and it never reads data tables or
//! environments.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use url::Url;

use super::query_error;
use crate::error::ApiError;
use crate::models::{DataSourceInfo, DataSourcesResponse};

const SOURCE_SELECT: &str = "\
    SELECT s.key, s.name, s.category, s.license, s.attribution, s.terms_url,
           s.enabled, s.license_status, s.consent_required, s.data_freshness,
           f.last_success_at
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    ORDER BY s.category, s.name, s.key";

/// Returns the trimmed URL only when it parses as an absolute `http` or
/// `https` URL. Anything else (javascript/data/file schemes, relative or
/// malformed values, blank strings) becomes `None`.
pub(crate) fn safe_terms_url(value: Option<String>) -> Option<String> {
    let raw = value?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let parsed = Url::parse(trimmed).ok()?;
    if matches!(parsed.scheme(), "http" | "https") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Lists the whole source catalog ordered by category, name, and key.
pub async fn list_data_sources(pool: &PgPool) -> Result<DataSourcesResponse, ApiError> {
    let rows = sqlx::query_as::<_, DataSourceRow>(SOURCE_SELECT)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "data source catalog list",
                "data source catalog list failed",
                "data sources unavailable",
                error,
            )
        })?;

    let sources = rows
        .into_iter()
        .map(|row| DataSourceInfo {
            key: row.key,
            name: row.name,
            category: row.category,
            license: row.license,
            attribution: row.attribution,
            terms_url: safe_terms_url(row.terms_url),
            enabled: row.enabled,
            license_status: row.license_status,
            consent_required: row.consent_required,
            data_freshness: row.data_freshness,
            last_success_at: row.last_success_at,
        })
        .collect();

    Ok(DataSourcesResponse {
        generated_at: Utc::now(),
        sources,
    })
}

#[derive(Debug, sqlx::FromRow)]
struct DataSourceRow {
    key: String,
    name: String,
    category: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    enabled: bool,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    last_success_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::safe_terms_url;

    #[test]
    fn accepts_http_and_https_terms_urls() {
        assert_eq!(
            safe_terms_url(Some("https://example.test/terms".to_string())),
            Some("https://example.test/terms".to_string())
        );
        assert_eq!(
            safe_terms_url(Some("  http://example.test/terms?x=1  ".to_string())),
            Some("http://example.test/terms?x=1".to_string())
        );
    }

    #[test]
    fn rejects_non_http_schemes_relative_and_malformed_urls() {
        for value in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "ftp://example.test/terms",
            "//example.test/terms",
            "/relative/terms",
            "not a url",
            "",
            "   ",
            "http://",
            "https://exa mple.test",
        ] {
            assert_eq!(
                safe_terms_url(Some(value.to_string())),
                None,
                "{value:?} must be rejected"
            );
        }
        assert_eq!(safe_terms_url(None), None);
    }
}
