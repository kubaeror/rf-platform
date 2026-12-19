//! `GET /api/v1/satellites/{norad_id}/passes.ics` — RFC 5545 pass calendar.
//!
//! Query validation, satellite lookup, TLE handling, and pass computation are
//! shared with the JSON `/passes` endpoint. Only the response rendering differs.

use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use rf_engine::satellite_pass::SatellitePass;

use crate::AppState;
use crate::db::satellite_passes;
use crate::error::ApiError;
use crate::models::SatellitePassesQuery;

use super::satellites::validate_pass_query;

/// Maximum RFC 5545 content line length in octets, excluding CRLF.
const ICS_MAX_LINE_OCTETS: usize = 75;

/// Escape one ICS TEXT value: backslash, semicolon, comma, and newlines.
/// Disallowed RFC 5545 TEXT control characters (C0 controls other than HTAB
/// and CR/LF, plus DEL and C1 controls) are dropped; CR/CRLF/LF become `\n`.
pub fn escape_ics_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 8);
    let mut chars = value.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            ';' => escaped.push_str("\\;"),
            ',' => escaped.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                escaped.push_str("\\n");
            }
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push('\t'),
            control if control.is_control() => {}
            other => escaped.push(other),
        }
    }
    escaped
}

/// RFC 5545 content-line folding at 75 octets, never splitting a UTF-8
/// character. Continuation lines start with one space that counts toward the
/// 75-octet limit.
fn fold_ics_line(line: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_octets = 0_usize;

    for character in line.chars() {
        let width = character.len_utf8();
        if current_octets + width > ICS_MAX_LINE_OCTETS {
            lines.push(current);
            current = String::new();
            current.push(' ');
            current_octets = 1;
        }
        current.push(character);
        current_octets += width;
    }
    lines.push(current);
    lines
}

fn format_ics_utc(at: DateTime<Utc>) -> String {
    at.format("%Y%m%dT%H%M%SZ").to_string()
}

/// Render a complete VCALENDAR for the passes. The calendar is valid even when
/// `passes` is empty (no VEVENT blocks). TLE lines are never included.
pub fn render_passes_ics(
    norad_id: i64,
    satellite_name: &str,
    generated_at: DateTime<Utc>,
    passes: &[SatellitePass],
) -> String {
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//RF Platform//Satellite Passes//PL".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        format!(
            "X-WR-CALNAME:{}",
            escape_ics_text(&format!("Rf Platform — przeloty {satellite_name}"))
        ),
    ];

    let dtstamp = format_ics_utc(generated_at);
    for pass in passes {
        let summary = escape_ics_text(&format!("Przelot {satellite_name}"));
        let description = escape_ics_text(&format!(
            "Maks. elewacja {:.1}°, azymut AOS {:.1}°, LOS {:.1}°",
            pass.max_elevation_deg, pass.aos_azimuth_deg, pass.los_azimuth_deg
        ));
        lines.extend([
            "BEGIN:VEVENT".to_string(),
            format!(
                "UID:rf-pass-{norad_id}-{}@rf-platform",
                pass.aos_at.timestamp()
            ),
            format!("DTSTAMP:{dtstamp}"),
            format!("DTSTART:{}", format_ics_utc(pass.aos_at)),
            format!("DTEND:{}", format_ics_utc(pass.los_at)),
            format!("SUMMARY:{summary}"),
            format!("DESCRIPTION:{description}"),
            "CATEGORIES:SATELLITE".to_string(),
            "END:VEVENT".to_string(),
        ]);
    }
    lines.push("END:VCALENDAR".to_string());

    let mut body = String::new();
    for line in lines {
        for folded in fold_ics_line(&line) {
            body.push_str(&folded);
            body.push_str("\r\n");
        }
    }
    body
}

/// RFC 5545 pass calendar for one satellite over the observer's time window.
pub async fn get_satellite_passes_ics(
    State(state): State<AppState>,
    Path(norad_id): Path<i64>,
    Query(query): Query<SatellitePassesQuery>,
) -> Result<Response, ApiError> {
    let parsed = validate_pass_query(query)?;
    let generated_at = Utc::now();
    let computed = satellite_passes::compute_passes_for(
        &state.db,
        norad_id,
        parsed.observer,
        parsed.hours,
        parsed.min_elevation_deg,
        parsed.limit as usize,
        generated_at,
    )
    .await?;

    let body = render_passes_ics(
        norad_id,
        &computed.satellite_name,
        computed.response.generated_at,
        &computed.response.passes,
    );
    let filename = format!("rf-passes-{norad_id}-{}.ics", generated_at.format("%Y%m%d"));
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|_| ApiError::internal("invalid calendar filename"))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(CONTENT_DISPOSITION, disposition);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));

    Ok((StatusCode::OK, headers, body).into_response())
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
            .single()
            .expect("valid timestamp")
    }

    #[test]
    fn escapes_ics_text_specials() {
        assert_eq!(
            escape_ics_text("a\\b;c,d\r\ne\nf"),
            "a\\\\b\\;c\\,d\\ne\\nf"
        );
    }

    #[test]
    fn escapes_ics_text_drops_disallowed_control_characters() {
        assert_eq!(
            escape_ics_text(
                "a\u{0000}\u{0001}\u{0002}\u{0007}\u{0008}\t\u{000B}\u{000C}\u{000E}\u{001F}\u{007F}\u{0085}b"
            ),
            "a\tb",
            "HTAB is allowed; other C0/DEL/C1 controls must be dropped"
        );
        assert_eq!(
            escape_ics_text("a\r\nb\rc\nd"),
            "a\\nb\\nc\\nd",
            "CR, CRLF, and LF become escaped newlines"
        );
        let escaped = escape_ics_text("name\u{0008} with \u{001B}controls");
        assert_eq!(escaped, "name with controls");
        assert!(
            escaped
                .chars()
                .all(|character| character == '\t' || !character.is_control())
        );
        assert!(
            !render_passes_ics(
                25544,
                "ISS\u{0001}\u{0008}\u{001B}",
                utc(2026, 12, 14, 10, 0, 0),
                &[]
            )
            .chars()
            .any(|character| character != '\t'
                && character != '\r'
                && character != '\n'
                && character.is_control())
        );
    }

    #[test]
    fn renders_empty_calendar_without_events() {
        let body = render_passes_ics(25544, "ISS", utc(2026, 12, 14, 10, 0, 0), &[]);
        assert_eq!(
            body,
            concat!(
                "BEGIN:VCALENDAR\r\n",
                "VERSION:2.0\r\n",
                "PRODID:-//RF Platform//Satellite Passes//PL\r\n",
                "CALSCALE:GREGORIAN\r\n",
                "X-WR-CALNAME:Rf Platform — przeloty ISS\r\n",
                "END:VCALENDAR\r\n",
            )
        );
        assert!(!body.contains("BEGIN:VEVENT"));
    }

    #[test]
    fn renders_events_with_escaped_fields_and_utc_times() {
        let pass = SatellitePass {
            aos_at: utc(2026, 12, 14, 12, 12, 0),
            los_at: utc(2026, 12, 14, 12, 20, 32),
            max_elevation_at: utc(2026, 12, 14, 12, 16, 15),
            max_elevation_deg: 62.4,
            aos_azimuth_deg: 215.1,
            los_azimuth_deg: 41.8,
            max_azimuth_deg: 284.7,
            duration_secs: 512,
        };
        let body = render_passes_ics(
            25544,
            "ISS, stacja; test\\x",
            utc(2026, 12, 14, 10, 0, 0),
            &[pass],
        );
        assert!(body.ends_with("\r\n"));
        assert!(!body.contains("\n\n"));
        assert!(body.contains("BEGIN:VEVENT\r\n"));
        assert!(body.contains("UID:rf-pass-25544-1797250320@rf-platform\r\n"));
        assert!(body.contains("DTSTAMP:20261214T100000Z\r\n"));
        assert!(body.contains("DTSTART:20261214T121200Z\r\n"));
        assert!(body.contains("DTEND:20261214T122032Z\r\n"));
        assert!(body.contains("SUMMARY:Przelot ISS\\, stacja\\; test\\\\x\r\n"));
        assert!(body.contains("CATEGORIES:SATELLITE\r\n"));
        assert!(
            body.contains("DESCRIPTION:Maks. elewacja 62.4°\\, azymut AOS 215.1°\\, LOS 41.8°\r\n")
        );
    }

    #[test]
    fn folds_long_utf8_lines_at_75_octets() {
        let name = "Żółć Bardzo Długa Nazwa Satelity Testowej Łączności Radiowej";
        let generated = utc(2026, 12, 14, 10, 0, 0);
        let body = render_passes_ics(25544, name, generated, &[]);
        assert!(body.ends_with("\r\n"), "{body:?}");
        let physical: Vec<&str> = body
            .strip_suffix("\r\n")
            .expect("trailing CRLF")
            .split("\r\n")
            .collect();
        for line in &physical {
            assert!(
                line.len() <= 75,
                "line exceeds 75 octets: {} bytes: {line}",
                line.len()
            );
        }
        assert!(
            physical.iter().any(|line| line.starts_with(' ')),
            "long UTF-8 line must use continuation lines: {physical:?}"
        );

        // RFC 5545 unfolding: remove CRLF and exactly one leading space.
        let mut unfolded: Vec<String> = Vec::new();
        for line in &physical {
            if let Some(continuation) = line.strip_prefix(' ') {
                unfolded
                    .last_mut()
                    .expect("continuation has a previous line")
                    .push_str(continuation);
            } else {
                unfolded.push(line.to_string());
            }
        }
        assert_eq!(
            unfolded,
            vec![
                "BEGIN:VCALENDAR".to_string(),
                "VERSION:2.0".to_string(),
                "PRODID:-//RF Platform//Satellite Passes//PL".to_string(),
                "CALSCALE:GREGORIAN".to_string(),
                format!("X-WR-CALNAME:Rf Platform — przeloty {name}"),
                "END:VCALENDAR".to_string(),
            ],
            "unfolding must round-trip the exact UTF-8 content"
        );
        assert_eq!(
            format!("{}\r\n", physical.join("\r\n")),
            body,
            "folded physical lines must reconstruct the body with CRLF endings"
        );
        assert_eq!(
            unfolded.last().map(String::as_str),
            Some("END:VCALENDAR"),
            "generated timestamp: {generated}"
        );
    }
}
