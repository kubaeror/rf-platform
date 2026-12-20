//! Shared safe helpers for the Wave 7 submarine cable workers.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, RETRY_AFTER};
use sqlx::PgConnection;

use crate::heartbeat::RunStats;

/// Owner allowlist limits shared by OSM and EMODnet cable parsers.
const MAX_OWNERS: usize = 20;
const MAX_OWNER_CHARS: usize = 200;

pub(crate) fn skipped_stats() -> RunStats {
    RunStats {
        skipped: true,
        ..RunStats::default()
    }
}

pub(crate) fn valid_lon_lat(lon: f64, lat: f64) -> bool {
    lon.is_finite()
        && lat.is_finite()
        && (-180.0..=180.0).contains(&lon)
        && (-90.0..=90.0).contains(&lat)
}

/// Splits an operator value on `;`, trims entries, drops non-company/contact
/// values and caps the allowlist at 20 owners of at most 200 characters.
pub(crate) fn sanitize_owner_entries(raw: Option<String>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut owners = Vec::new();
    let mut seen = HashSet::new();
    for part in raw.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let char_count = trimmed.chars().count();
        if !(1..=MAX_OWNER_CHARS).contains(&char_count)
            || trimmed.contains('@')
            || trimmed.starts_with('+')
            || trimmed.chars().any(char::is_control)
        {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            owners.push(trimmed.to_string());
            if owners.len() == MAX_OWNERS {
                break;
            }
        }
    }
    owners
}

/// Applies the same owner allowlist normalization to manually supplied vectors.
pub(crate) fn normalize_owner_vec(values: &[String]) -> Vec<String> {
    let mut owners = Vec::new();
    let mut seen = HashSet::new();
    for entry in values {
        for part in entry.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let char_count = trimmed.chars().count();
            if !(1..=MAX_OWNER_CHARS).contains(&char_count)
                || trimmed.contains('@')
                || trimmed.starts_with('+')
                || trimmed.chars().any(char::is_control)
            {
                continue;
            }
            if seen.insert(trimmed.to_string()) {
                owners.push(trimmed.to_string());
                if owners.len() == MAX_OWNERS {
                    return owners;
                }
            }
        }
    }
    owners
}

pub(crate) fn is_loopback_endpoint(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

pub(crate) fn retry_after_duration(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?;
    let retry_at = fetch_runtime::policy::parse_retry_after(Some(raw), now)?;
    (retry_at - now).to_std().ok()
}

fn retry_delay(url: &str, attempt: u32, backoff_base: Duration, backoff_max: Duration) -> Duration {
    if is_loopback_endpoint(url) {
        return Duration::ZERO;
    }
    let delay = fetch_runtime::policy::backoff_delay(
        attempt,
        chrono::Duration::from_std(backoff_base).unwrap_or_default(),
        chrono::Duration::from_std(backoff_max).unwrap_or_default(),
    );
    delay.to_std().unwrap_or(backoff_max)
}

/// Shared failure classification for the two cable fetch loops.
pub(crate) enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
        rate_limited: bool,
    },
    Fatal(String),
}

#[derive(Clone, Copy)]
pub(crate) struct RetryOptions {
    pub max_attempts: u32,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    pub max_retry_after_sleep: Duration,
}

pub(crate) enum RetryAction {
    Sleep(Duration),
    RecordAndFail,
}

pub(crate) struct RetryFailure {
    pub message: String,
    pub retry_after: Option<Duration>,
    pub rate_limited: bool,
}

pub(crate) struct RetryPlan {
    pub action: RetryAction,
    pub message: String,
    pub next_allowed_at: DateTime<Utc>,
    pub rate_limited: bool,
}

/// Plans the common retry/backoff/Retry-After decision after a retryable
/// failure. Long Retry-After values fail immediately for the hourly worker
/// retry; loopback endpoints never sleep in tests.
pub(crate) fn plan_retry(
    url: &str,
    label: &str,
    attempt: u32,
    options: &RetryOptions,
    now: DateTime<Utc>,
    failure: RetryFailure,
) -> RetryPlan {
    let raw_message = failure.message;
    let retry_after = failure.retry_after;
    let rate_limited = failure.rate_limited;
    let fallback_seconds = if rate_limited { 60 } else { 300 };
    let next_allowed_at = now
        + retry_after
            .and_then(|delay| chrono::Duration::from_std(delay).ok())
            .unwrap_or_else(|| chrono::Duration::seconds(fallback_seconds));
    if attempt + 1 >= options.max_attempts {
        return RetryPlan {
            action: RetryAction::RecordAndFail,
            message: format!(
                "{label} failed after {} attempts: {raw_message}",
                options.max_attempts
            ),
            next_allowed_at,
            rate_limited,
        };
    }
    if let Some(delay) = retry_after {
        if delay > options.max_retry_after_sleep {
            let abort_message = format!(
                "{raw_message} (Retry-After {}s; the worker retries hourly)",
                delay.as_secs()
            );
            let abort_next = now
                + chrono::Duration::from_std(delay)
                    .unwrap_or_else(|_| chrono::Duration::seconds(60));
            return RetryPlan {
                action: RetryAction::RecordAndFail,
                message: abort_message,
                next_allowed_at: abort_next,
                rate_limited,
            };
        }
        let delay = if is_loopback_endpoint(url) {
            Duration::ZERO
        } else {
            delay
        };
        return RetryPlan {
            action: RetryAction::Sleep(delay),
            message: raw_message,
            next_allowed_at,
            rate_limited: false,
        };
    }
    let delay = retry_delay(url, attempt, options.backoff_base, options.backoff_max);
    RetryPlan {
        action: RetryAction::Sleep(delay),
        message: raw_message,
        next_allowed_at,
        rate_limited: false,
    }
}

/// Nearest active city within `radius_m` meters of `(lon, lat)`.
pub(crate) async fn nearest_city(
    conn: &mut PgConnection,
    point: (f64, f64),
    radius_m: f64,
) -> Result<Option<(i64, String)>> {
    let (lon, lat) = point;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.country_code::text
         FROM network_cities c
         WHERE c.active
           AND ST_DWithin(
               c.location,
               ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography,
               $3
           )
         ORDER BY ST_Distance(
             c.location,
             ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography
         )
         LIMIT 1",
    )
    .bind(lon)
    .bind(lat)
    .bind(radius_m)
    .fetch_optional(conn)
    .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_helpers_filter_and_cap() {
        let raw = format!(
            "Good Co; bad@example.test; +48000 123; Bad\nControl; {}; Good Co",
            "x".repeat(201)
        );
        let owners = sanitize_owner_entries(Some(raw.clone()));
        assert_eq!(owners, vec!["Good Co"]);
        let many = (0..25)
            .map(|index| format!("Co {index}"))
            .collect::<Vec<_>>()
            .join(";");
        assert_eq!(sanitize_owner_entries(Some(many.clone())).len(), 20);
        assert_eq!(normalize_owner_vec(&[raw, many]).len(), 20);
    }

    #[test]
    fn retry_plan_handles_long_retry_after_and_loopback() {
        let now = Utc::now();
        let options = RetryOptions {
            max_attempts: 3,
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            max_retry_after_sleep: Duration::from_secs(5),
        };
        let abort = plan_retry(
            "https://example.invalid/api",
            "Test request",
            0,
            &options,
            now,
            RetryFailure {
                message: "failed".to_string(),
                retry_after: Some(Duration::from_secs(120)),
                rate_limited: true,
            },
        );
        assert!(matches!(abort.action, RetryAction::RecordAndFail));
        assert!(abort.rate_limited);
        assert!(abort.message.contains("Retry-After 120s"));
        assert!(abort.next_allowed_at > now);

        let sleep = plan_retry(
            "http://127.0.0.1:8080/api",
            "Test request",
            0,
            &options,
            now,
            RetryFailure {
                message: "failed".to_string(),
                retry_after: None,
                rate_limited: false,
            },
        );
        match sleep.action {
            RetryAction::Sleep(delay) => assert!(delay.is_zero()),
            RetryAction::RecordAndFail => panic!("loopback transient failure should retry"),
        }
    }

    #[test]
    fn coordinate_bounds_are_enforced() {
        assert!(valid_lon_lat(18.0, 54.0));
        assert!(valid_lon_lat(-180.0, -90.0));
        assert!(!valid_lon_lat(181.0, 54.0));
        assert!(!valid_lon_lat(18.0, 91.0));
        assert!(!valid_lon_lat(f64::NAN, 54.0));
    }
}
