use chrono::{DateTime, Duration, Utc};

pub fn parse_retry_after(value: Option<&str>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }

    if let Ok(seconds) = value.parse::<i64>() {
        if seconds < 0 {
            return None;
        }
        let delta = Duration::try_seconds(seconds)?;
        return now.checked_add_signed(delta);
    }

    let parsed = DateTime::parse_from_rfc2822(value)
        .ok()?
        .with_timezone(&Utc);
    (parsed > now).then_some(parsed)
}

pub fn backoff_delay(attempt: u32, base: Duration, max: Duration) -> Duration {
    let factor = 1_i64.checked_shl(attempt.min(31)).unwrap_or(i64::MAX);
    let multiplier = factor.min(i64::from(i32::MAX)) as i32;
    base.checked_mul(multiplier).unwrap_or(max).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[test]
    fn retry_after_accepts_delta_seconds() {
        assert_eq!(parse_retry_after(Some("120"), at(0)), Some(at(120)));
    }

    #[test]
    fn retry_after_accepts_http_date() {
        assert_eq!(
            parse_retry_after(Some("Thu, 01 Jan 2026 00:02:00 GMT"), at(0)),
            Some(at(120))
        );
    }

    #[test]
    fn retry_after_rejects_invalid_and_past_values() {
        assert_eq!(parse_retry_after(None, at(0)), None);
        assert_eq!(parse_retry_after(Some("later"), at(0)), None);
        assert_eq!(
            parse_retry_after(Some("Wed, 21 Oct 2015 07:28:00 GMT"), at(0)),
            None,
            "a date before now must not move the clock backwards"
        );
    }

    #[test]
    fn retry_after_overflow_is_rejected_without_panicking() {
        assert_eq!(parse_retry_after(Some(&i64::MAX.to_string()), at(0)), None);
        assert_eq!(parse_retry_after(Some("999999999999999"), at(0)), None);
    }

    #[test]
    fn backoff_doubles_and_caps() {
        let base = Duration::seconds(5);
        let max = Duration::seconds(40);
        assert_eq!(backoff_delay(0, base, max), base);
        assert_eq!(backoff_delay(1, base, max), Duration::seconds(10));
        assert_eq!(backoff_delay(3, base, max), max);
        assert_eq!(backoff_delay(99, base, max), max);
    }
}
