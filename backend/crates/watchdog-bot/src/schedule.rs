//! Watchdog quiet-hours and daily-digest schedule helpers.
//!
//! All local-time decisions use the fixed `Europe/Warsaw` timezone. Quiet hours
//! are stored as minutes since local midnight; a window where `start > end`
//! wraps past midnight. DST transitions are resolved by building local datetimes
//! in `chrono-tz` and converting the chosen instant back to UTC.

use chrono::{DateTime, Duration, LocalResult, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Europe::Warsaw;

/// Local minute of day (0..1439) in `Europe/Warsaw`.
pub fn local_minute(now: DateTime<Utc>) -> u16 {
    let local = now.with_timezone(&Warsaw);
    u16::try_from(local.hour() * 60 + local.minute()).unwrap_or(0)
}

/// Whether `now` falls inside the configured local quiet window.
///
/// A missing or invalid pair is never quiet. For `start < end`, the window is
/// `start <= minute < end`; for `start > end` it wraps midnight and is
/// `minute >= start || minute < end`.
pub fn is_quiet(start_min: Option<i16>, end_min: Option<i16>, now: DateTime<Utc>) -> bool {
    let (Some(start), Some(end)) = (start_min, end_min) else {
        return false;
    };
    let Some((start, end)) = quiet_bounds(start, end) else {
        return false;
    };

    let minute = local_minute(now);
    if start < end {
        start <= minute && minute < end
    } else {
        minute >= start || minute < end
    }
}

fn quiet_bounds(start_min: i16, end_min: i16) -> Option<(u16, u16)> {
    let start = u16::try_from(start_min).ok()?;
    let end = u16::try_from(end_min).ok()?;
    (start < 1440 && end < 1440 && start != end).then_some((start, end))
}

/// Next UTC instant at which the quiet window ends, strictly after `now`.
///
/// The returned instant is the next local occurrence of `end_min` in
/// `Europe/Warsaw`, validated with the same start/end rules as [`is_quiet`]
/// (so an invalid pair cannot silently produce a deferral). Spring-forward
/// gaps resolve to the first valid local instant after the missing time;
/// fall-back overlaps pick the earliest occurrence strictly after `now`.
pub fn next_quiet_end(start_min: i16, end_min: i16, now: DateTime<Utc>) -> DateTime<Utc> {
    let Some((_, end_min)) = quiet_bounds(start_min, end_min) else {
        return now + Duration::hours(24);
    };
    let end_time = NaiveTime::from_hms_opt(u32::from(end_min / 60), u32::from(end_min % 60), 0)
        .unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).expect("midnight is valid"));

    let local_today = now.with_timezone(&Warsaw).date_naive();
    for day_offset in 0..=2_i64 {
        let date = local_today + Duration::days(day_offset);
        let naive = NaiveDateTime::new(date, end_time);
        let mut candidates = resolve_local_candidates(naive);
        candidates.sort();
        if let Some(candidate) = candidates.into_iter().find(|candidate| *candidate > now) {
            return candidate;
        }
    }

    // The loop above always finds tomorrow's occurrence; keep a safe fallback
    // for pathological clocks rather than panicking.
    now + Duration::hours(24)
}

fn resolve_local_candidates(naive: NaiveDateTime) -> Vec<DateTime<Utc>> {
    match Warsaw.from_local_datetime(&naive) {
        LocalResult::Single(value) => vec![value.with_timezone(&Utc)],
        LocalResult::Ambiguous(first, second) => {
            vec![first.with_timezone(&Utc), second.with_timezone(&Utc)]
        }
        LocalResult::None => {
            // A spring-forward gap (e.g. 02:30 on the last Sunday of March):
            // advance minute by minute to the first representable local time.
            for minutes in 1..=180_i64 {
                let shifted = naive + Duration::minutes(minutes);
                match Warsaw.from_local_datetime(&shifted) {
                    LocalResult::Single(value) => return vec![value.with_timezone(&Utc)],
                    LocalResult::Ambiguous(first, second) => {
                        return vec![first.with_timezone(&Utc), second.with_timezone(&Utc)];
                    }
                    LocalResult::None => {}
                }
            }
            vec![]
        }
    }
}

/// Whether a daily digest is due at `now`.
///
/// A digest must be enabled, the local hour must have reached `digest_hour`,
/// and the local calendar date must differ from the date of `last_digest_at`
/// (if any). With no previous digest, any time at or after `digest_hour` is
/// due.
pub fn digest_due(
    digest_enabled: bool,
    digest_hour: i16,
    last_digest_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    if !digest_enabled {
        return false;
    }
    let local_now = now.with_timezone(&Warsaw);
    let hour = i16::try_from(local_now.hour()).unwrap_or(0);
    if hour < digest_hour.clamp(0, 23) {
        return false;
    }
    match last_digest_at {
        Some(last) => last.with_timezone(&Warsaw).date_naive() != local_now.date_naive(),
        None => true,
    }
}

/// Whether a daily digest is due after accounting for quiet hours.
///
/// The digest occurrence for each local calendar day is `digest_hour` local
/// time; if that instant falls inside a valid quiet-hours window, the
/// occurrence is pushed to the quiet window's end (the same `next_quiet_end`
/// used by the dispatcher). A deferred occurrence keeps its effective local
/// date so a digest due after quiet ends still runs once per day. A watchdog
/// with no previous digest waits for today's effective occurrence. The caller
/// still checks [`is_quiet`] for `now` so an in-progress quiet window suppresses
/// even a catch-up digest.
pub fn digest_due_with_quiet(
    digest_enabled: bool,
    digest_hour: i16,
    quiet_hours_start_min: Option<i16>,
    quiet_hours_end_min: Option<i16>,
    last_digest_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    if !digest_enabled {
        return false;
    }

    let local_date = now.with_timezone(&Warsaw).date_naive();
    let mut latest_due: Option<DateTime<Utc>> = None;
    for days_back in 0..=3 {
        let date = local_date - Duration::days(days_back);
        let candidate = effective_digest_instant(
            date,
            digest_hour,
            quiet_hours_start_min,
            quiet_hours_end_min,
        );
        if candidate <= now {
            latest_due = Some(candidate);
            break;
        }
    }
    let Some(latest_due) = latest_due else {
        return false;
    };
    let latest_date = latest_due.with_timezone(&Warsaw).date_naive();
    match last_digest_at {
        None => latest_date == local_date,
        Some(last) => latest_date > last.with_timezone(&Warsaw).date_naive(),
    }
}

fn effective_digest_instant(
    date: chrono::NaiveDate,
    digest_hour: i16,
    quiet_hours_start_min: Option<i16>,
    quiet_hours_end_min: Option<i16>,
) -> DateTime<Utc> {
    let instant = local_digest_instant(date, digest_hour);
    if is_quiet(quiet_hours_start_min, quiet_hours_end_min, instant)
        && let (Some(start), Some(end)) = (quiet_hours_start_min, quiet_hours_end_min)
    {
        next_quiet_end(start, end, instant)
    } else {
        instant
    }
}

fn local_digest_instant(date: chrono::NaiveDate, digest_hour: i16) -> DateTime<Utc> {
    let hour = u32::try_from(digest_hour.clamp(0, 23)).unwrap_or(0);
    let naive = NaiveDateTime::new(
        date,
        NaiveTime::from_hms_opt(hour, 0, 0).expect("digest hour is valid"),
    );
    let mut candidates = resolve_local_candidates(naive);
    candidates.sort();
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| Utc.from_utc_datetime(&naive))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("valid RFC3339 timestamp")
            .with_timezone(&Utc)
    }

    #[test]
    fn local_minute_uses_warsaw_time() {
        assert_eq!(local_minute(utc("2026-12-17T23:15:00Z")), 15);
        assert_eq!(local_minute(utc("2026-12-17T22:15:00Z")), 23 * 60 + 15);
        assert_eq!(local_minute(utc("2026-06-17T22:15:00Z")), 15);
    }

    #[test]
    fn is_quiet_handles_daytime_and_wrapping_nights() {
        // 22:00-07:00 wraps midnight.
        let start = Some(22 * 60);
        let end = Some(7 * 60);
        assert!(is_quiet(start, end, utc("2026-12-17T22:00:00Z"))); // 23:00 local
        assert!(is_quiet(start, end, utc("2026-12-18T05:59:00Z"))); // 06:59 local
        assert!(!is_quiet(start, end, utc("2026-12-18T06:00:00Z"))); // 07:00 local
        assert!(!is_quiet(start, end, utc("2026-12-17T20:59:00Z"))); // 21:59 local

        // 09:00-17:30 does not wrap.
        assert!(is_quiet(
            Some(9 * 60),
            Some(17 * 60 + 30),
            utc("2026-12-17T08:00:00Z")
        ));
        assert!(!is_quiet(
            Some(9 * 60),
            Some(17 * 60 + 30),
            utc("2026-12-17T07:59:00Z")
        ));
        assert!(!is_quiet(
            Some(9 * 60),
            Some(17 * 60 + 30),
            utc("2026-12-17T16:30:00Z")
        ));
        assert!(!is_quiet(None, None, utc("2026-12-17T23:00:00Z")));
        assert!(!is_quiet(Some(60), Some(60), utc("2026-12-17T23:00:00Z")));
    }

    #[test]
    fn next_quiet_end_handles_a_normal_night_across_midnight() {
        // 2026-12-17 23:30 UTC = 2026-12-18 00:30 CET (+01:00).
        let now = utc("2026-12-17T23:30:00Z");
        // 07:00 CET on Dec 18 is 06:00 UTC.
        assert_eq!(
            next_quiet_end(22 * 60, 7 * 60, now),
            utc("2026-12-18T06:00:00Z")
        );
        // Before midnight still lands on the same local morning.
        assert_eq!(
            next_quiet_end(22 * 60, 7 * 60, utc("2026-12-17T22:15:00Z")),
            utc("2026-12-18T06:00:00Z")
        );
    }

    #[test]
    fn next_quiet_end_handles_spring_forward_dst() {
        // 2026-03-29: clocks jump from 02:00 CET to 03:00 CEST at 01:00 UTC.
        let now = utc("2026-03-28T23:30:00Z"); // 00:30 CET Mar 29
        // 07:00 CEST Mar 29 is 05:00 UTC.
        assert_eq!(
            next_quiet_end(22 * 60, 7 * 60, now),
            utc("2026-03-29T05:00:00Z")
        );
        // A 02:30 end that does not exist resolves to 03:00 CEST = 01:00 UTC.
        assert_eq!(
            next_quiet_end(22 * 60, 2 * 60 + 30, now),
            utc("2026-03-29T01:00:00Z")
        );
    }

    #[test]
    fn next_quiet_end_handles_fall_back_dst() {
        // 2026-10-25: clocks fall from 03:00 CEST to 02:00 CET at 01:00 UTC.
        let now = utc("2026-10-24T22:30:00Z"); // 00:30 CEST Oct 25
        // 07:00 CET Oct 25 is 06:00 UTC.
        assert_eq!(
            next_quiet_end(22 * 60, 7 * 60, now),
            utc("2026-10-25T06:00:00Z")
        );
        // Ambiguous 02:30: the first 02:30 is 00:30 UTC, the second is 01:30 UTC.
        assert_eq!(
            next_quiet_end(22 * 60, 2 * 60 + 30, utc("2026-10-24T23:45:00Z")),
            utc("2026-10-25T00:30:00Z")
        );
        // During the repeated hour the next occurrence is the second 02:30.
        assert_eq!(
            next_quiet_end(22 * 60, 2 * 60 + 30, utc("2026-10-25T01:15:00Z")),
            utc("2026-10-25T01:30:00Z")
        );
    }

    #[test]
    fn digest_due_checks_enabled_hour_and_local_date() {
        let now = utc("2026-12-17T12:00:00Z"); // 13:00 CET
        assert!(digest_due(true, 8, None, now));
        assert!(digest_due(true, 13, None, now));
        assert!(!digest_due(true, 14, None, now));
        assert!(!digest_due(false, 8, None, now));

        let same_day = utc("2026-12-17T08:00:00Z"); // 09:00 CET
        assert!(!digest_due(true, 8, Some(same_day), now));
        let previous_day = utc("2026-12-16T23:30:00Z"); // 00:30 CET Dec 17
        assert!(!digest_due(true, 8, Some(previous_day), now));
        let yesterday = utc("2026-12-16T12:00:00Z");
        assert!(digest_due(true, 8, Some(yesterday), now));
    }

    #[test]
    fn digest_due_with_quiet_defers_occurrences_inside_the_window() {
        // 09:00-17:00 local quiet; digest at 12:00 local (+01:00 => 11:00 UTC).
        let start = Some(9 * 60);
        let end = Some(17 * 60);
        assert!(!digest_due_with_quiet(
            true,
            12,
            start,
            end,
            None,
            utc("2026-12-17T10:59:00Z") // 11:59 local, still quiet
        ));
        // 17:00 local = 16:00 UTC: the occurrence is deferred to window end.
        assert!(digest_due_with_quiet(
            true,
            12,
            start,
            end,
            None,
            utc("2026-12-17T16:00:00Z")
        ));
        assert!(!digest_due_with_quiet(
            true,
            12,
            start,
            end,
            Some(utc("2026-12-17T16:00:00Z")),
            utc("2026-12-17T18:00:00Z") // 19:00 local same day
        ));
        assert!(digest_due_with_quiet(
            true,
            12,
            start,
            end,
            Some(utc("2026-12-17T16:00:00Z")),
            utc("2026-12-18T16:00:00Z")
        ));

        // Overnight quiet 22:00-07:00 with digest at 23:00 local: the
        // occurrence is pushed to 07:00 next local morning and does not fire
        // again until the next day's 07:00.
        let night_start = Some(22 * 60);
        let night_end = Some(7 * 60);
        assert!(!digest_due_with_quiet(
            true,
            23,
            night_start,
            night_end,
            None,
            utc("2026-12-17T05:00:00Z") // 06:00 CET, still quiet
        ));
        assert!(is_quiet(
            night_start,
            night_end,
            utc("2026-12-17T22:30:00Z")
        ));
        // 07:00 CET on Dec 17 is the deferred end of Dec 16's occurrence.
        assert!(digest_due_with_quiet(
            true,
            23,
            night_start,
            night_end,
            None,
            utc("2026-12-17T06:00:00Z")
        ));
        assert!(digest_due_with_quiet(
            true,
            23,
            night_start,
            night_end,
            Some(utc("2026-12-17T06:00:00Z")),
            utc("2026-12-18T12:00:00Z")
        ));
        assert!(!digest_due_with_quiet(
            true,
            23,
            night_start,
            night_end,
            Some(utc("2026-12-18T06:00:00Z")),
            utc("2026-12-18T12:00:00Z")
        ));
        assert!(digest_due_with_quiet(
            true,
            23,
            night_start,
            night_end,
            Some(utc("2026-12-18T06:00:00Z")),
            utc("2026-12-19T06:00:00Z")
        ));
    }

    #[test]
    fn next_quiet_end_rejects_invalid_windows() {
        let now = utc("2026-12-17T22:30:00Z");
        assert_eq!(
            next_quiet_end(60, 60, now),
            now + Duration::hours(24),
            "equal bounds are invalid"
        );
        assert_eq!(
            next_quiet_end(22 * 60, 1440, now),
            now + Duration::hours(24),
            "out-of-range bounds are invalid"
        );
    }
}
