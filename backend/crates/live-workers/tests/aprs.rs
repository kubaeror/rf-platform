//! APRS parser fixture tests. No network and no database are used.
//!
//! The raw lines are public amateur packets already visible on APRS-IS, as
//! recorded by the read-only C5 research probe.

use chrono::{DateTime, Utc};
use serde_json::Value;

use live_workers::config::Bbox;
use live_workers::sources::aprs::{AprsFilter, login_line, parse_tnc2_at};

const FIXTURES: &str = include_str!("fixtures/aprs_samples.json");

fn fixture_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-04T02:16:39Z")
        .expect("fixture timestamp")
        .with_timezone(&Utc)
}

fn close(actual: Option<f64>, expected: f64) -> bool {
    actual.is_some_and(|value| (value - expected).abs() < 1e-4)
}

#[test]
fn every_fixture_parses_to_the_recorded_values() {
    let fixtures: Vec<Value> = serde_json::from_str(FIXTURES).expect("fixtures parse");
    let now = fixture_time();

    for fixture in fixtures {
        let name = fixture["name"].as_str().expect("fixture name");
        let raw = fixture["raw"].as_str().expect("raw line");
        let packet = parse_tnc2_at(raw, now).unwrap_or_else(|error| panic!("{name}: {error}"));

        assert_eq!(
            packet.packet_type,
            fixture["packet_type"].as_str().expect("packet type"),
            "{name}"
        );

        if let Some(expected) = fixture["lat"].as_f64() {
            assert!(close(packet.lat, expected), "{name}: lat {:?}", packet.lat);
        }
        if let Some(expected) = fixture["lon"].as_f64() {
            assert!(close(packet.lon, expected), "{name}: lon {:?}", packet.lon);
        }
        if let Some(expected) = fixture["speed_kmh"].as_f64() {
            assert!(
                close(packet.speed_kmh, expected),
                "{name}: speed {:?}",
                packet.speed_kmh
            );
        }
        if let Some(expected) = fixture["course_deg"].as_f64() {
            assert!(
                close(packet.course_deg, expected),
                "{name}: course {:?}",
                packet.course_deg
            );
        }
        if let Some(expected) = fixture["altitude_m"].as_f64() {
            assert!(
                close(packet.altitude_m, expected),
                "{name}: altitude {:?}",
                packet.altitude_m
            );
        }
        if let Some(expected) = fixture["comment"].as_str() {
            assert_eq!(packet.comment.as_deref(), Some(expected), "{name}: comment");
        }
        if let Some(expected) = fixture["symbol"].as_str() {
            let mut chars = expected.chars();
            assert_eq!(packet.symbol_table, chars.next(), "{name}: table");
            assert_eq!(packet.symbol_code, chars.next(), "{name}: code");
        }
        if let Some(weather) = fixture.get("weather").or(Some(&fixture)) {
            if let Some(expected) = weather["temp_c"].as_f64() {
                let value = packet.weather.as_ref().and_then(|w| w["temp_c"].as_f64());
                assert!(close(value, expected), "{name}: temp_c {value:?}");
            }
            if let Some(expected) = weather["humidity_pct"].as_f64() {
                let value = packet
                    .weather
                    .as_ref()
                    .and_then(|w| w["humidity_pct"].as_f64());
                assert!(close(value, expected), "{name}: humidity {value:?}");
            }
            if let Some(expected) = weather["pressure_hpa"].as_f64() {
                let value = packet
                    .weather
                    .as_ref()
                    .and_then(|w| w["pressure_hpa"].as_f64());
                assert!(close(value, expected), "{name}: pressure {value:?}");
            }
        }
        if let Some(expected) = fixture["sequence"].as_str() {
            let telemetry = packet.telemetry.expect("telemetry");
            assert_eq!(telemetry["sequence"], expected, "{name}: sequence");
            assert_eq!(telemetry["analog"], fixture["analog"], "{name}: analog");
            assert_eq!(telemetry["digital"], fixture["digital"], "{name}: digital");
        }
    }
}

#[test]
fn parser_rejects_malformed_and_out_of_range_lines() {
    let now = fixture_time();
    for raw in [
        "",
        "not a tnc2 line",
        "SP5ABC-123>APRS:!5354.41N/01414.42E#",
        "SP5ABC>APRS:!9154.41N/01414.42E#",
        "SP5ABC>APRS:!5354.41N/18114.42E#",
        "SP5ABC>APRS:'SHORT",
        "SP5ABC>APRS:;OBJECT",
    ] {
        assert!(parse_tnc2_at(raw, now).is_err(), "{raw:?} must be rejected");
    }
}

#[test]
fn filter_enforces_the_poland_bbox_and_duplicate_window() {
    let mut filter = AprsFilter::new(Bbox {
        min_lon: 13.8,
        min_lat: 48.8,
        max_lon: 24.8,
        max_lat: 55.2,
    });
    let now = fixture_time();
    let raw = "SP5ABC>APRS:!5354.41N/01414.42E#";
    let packet = parse_tnc2_at(raw, now).expect("packet");

    assert!(filter.accept(packet.clone(), now).is_some());
    assert!(
        filter.accept(packet, now).is_none(),
        "duplicate within 30 s"
    );

    let outside = parse_tnc2_at("SP5ABC>APRS:!4040.00N/01010.00E#", now).expect("packet");
    assert!(filter.accept(outside, now).is_none(), "outside the bbox");
}

#[test]
fn login_line_is_receive_only() {
    let line = login_line(
        "SP5ABC",
        "rf-platform-live-workers",
        "0.1",
        "a/55.2/13.8/48.8/24.8",
    )
    .expect("login line");
    assert_eq!(
        line,
        "user SP5ABC pass -1 vers rf-platform-live-workers 0.1 filter a/55.2/13.8/48.8/24.8\r\n"
    );

    assert!(login_line("", "app", "1", "a/1/1/0/2").is_err());
    assert!(login_line("N0CALL", "app", "1", "a/1/1/0/2").is_err());
}
