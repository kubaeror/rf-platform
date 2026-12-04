//! Unit tests for the NOAA SWPC parsers and product/cadence map.
//!
//! Fixtures are static copies from 2026-12-04. No test here touches the network
//! or a database. The sampling of the large RTSW/X-ray/proton arrays keeps the
//! full 24-hour span while making the fixtures reviewable.

use chrono::{DateTime, NaiveDate, TimeZone, Timelike, Utc};
use serde_json::Value;
use worker_runtime::sources::noaa_swpc::{
    P_ALERTS, P_DRAP_HAF_MAX, P_DRAP_HAF_MEAN, P_F107, P_IMF_BT, P_IMF_BZ_GSM, P_KP_1M, P_KP_3H,
    P_KP_FORECAST, P_PROTON_FLUX, P_SCALES, P_SOLAR_CYCLE_F107, P_SOLAR_CYCLE_SSN,
    P_SOLAR_WIND_DENSITY, P_SOLAR_WIND_SPEED, P_XRAY_FLARE, P_XRAY_FLUX, PRODUCTS, ProductGroup,
    is_due, parse_alerts, parse_drap_haf, parse_dst, parse_f107_30d, parse_f107_summary,
    parse_kp_1m, parse_kp_3h, parse_kp_forecast, parse_mag_1m, parse_mag_summary, parse_protons_1d,
    parse_scales, parse_solar_cycle, parse_wind_1m, parse_wind_summary, parse_xray_latest,
    parse_xrays_1d,
};

const KP_3H: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_3h.json");
const KP_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_1m.json");
const KP_FORECAST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_forecast.json");
const SCALES: &[u8] = include_bytes!("fixtures/phase_c9/noaa/scales.json");
const ALERTS: &[u8] = include_bytes!("fixtures/phase_c9/noaa/alerts.json");
const WIND_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_summary.json");
const MAG_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_mag_summary.json");
const F107_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/f107_summary.json");
const WIND_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_1m.json");
const MAG_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_mag_1m.json");
const XRAY_1D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/xray_1d.json");
const XRAY_LATEST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/xray_flares_latest.json");
const PROTON_1D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/proton_1d.json");
const F107_30D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/f107_30d.json");
const SOLAR_CYCLE: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_cycle.json");
const DST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/dst.json");
const DRAP: &[u8] = include_bytes!("fixtures/phase_c9/noaa/drap_global_frequencies.txt");

fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
        .unwrap()
}

fn mutate(body: &[u8], change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(body).expect("fixture is JSON");
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

fn product<'a>(
    observations: &'a [worker_runtime::sources::noaa_swpc::Observation],
    name: &str,
) -> Vec<&'a worker_runtime::sources::noaa_swpc::Observation> {
    observations
        .iter()
        .filter(|observation| observation.product == name)
        .collect()
}

#[test]
fn product_map_matches_the_brief_cadences_and_groups() {
    let fast: Vec<&str> = PRODUCTS
        .iter()
        .filter(|spec| spec.group == ProductGroup::Fast)
        .map(|spec| spec.name)
        .collect();
    assert_eq!(
        fast,
        vec![
            "kp_1m",
            "scales",
            "alerts",
            "solar_wind_speed_summary",
            "solar_wind_mag_summary",
            "f107_summary",
            "xray_latest",
            "drap_haf",
        ]
    );
    assert_eq!(ProductGroup::Fast.expected_interval_secs(), 300);
    assert_eq!(ProductGroup::Fast.stale_after_secs(), 900);

    let medium: Vec<&str> = PRODUCTS
        .iter()
        .filter(|spec| spec.group == ProductGroup::Medium)
        .map(|spec| spec.name)
        .collect();
    assert_eq!(medium, vec!["kp_3h", "kp_forecast", "xray_1d", "proton_1d"]);
    assert_eq!(ProductGroup::Medium.expected_interval_secs(), 900);
    assert_eq!(ProductGroup::Medium.stale_after_secs(), 2_700);

    let slow: Vec<&str> = PRODUCTS
        .iter()
        .filter(|spec| spec.group == ProductGroup::Slow)
        .map(|spec| spec.name)
        .collect();
    assert_eq!(slow, vec!["solar_wind_1m", "solar_wind_mag_1m"]);
    assert_eq!(ProductGroup::Slow.expected_interval_secs(), 3_600);
    assert_eq!(ProductGroup::Slow.stale_after_secs(), 10_800);

    let daily: Vec<&str> = PRODUCTS
        .iter()
        .filter(|spec| spec.group == ProductGroup::Daily)
        .map(|spec| spec.name)
        .collect();
    assert_eq!(daily, vec!["f107_30d", "solar_cycle", "dst"]);
    assert_eq!(ProductGroup::Daily.expected_interval_secs(), 86_400);
    assert_eq!(ProductGroup::Daily.stale_after_secs(), 259_200);

    assert_eq!(PRODUCTS.len(), 17);
    assert!(PRODUCTS.iter().all(|spec| spec.path.starts_with('/')));
}

#[test]
fn due_gating_uses_success_cadence_and_cache_backoff_for_retries() {
    let now = utc(2026, 12, 4, 10, 0, 0);
    // Never succeeded and no backoff: due immediately.
    assert!(is_due(None, false, None, 300, now));
    // Normal cadence is measured from the last success.
    assert!(is_due(
        Some(now - chrono::Duration::seconds(300)),
        false,
        None,
        300,
        now
    ));
    assert!(!is_due(
        Some(now - chrono::Duration::seconds(299)),
        false,
        None,
        300,
        now
    ));
    assert!(!is_due(
        Some(now - chrono::Duration::seconds(400)),
        false,
        Some(now + chrono::Duration::seconds(1)),
        300,
        now
    ));
    assert!(is_due(
        Some(now - chrono::Duration::seconds(400)),
        false,
        Some(now - chrono::Duration::seconds(1)),
        300,
        now
    ));
    // A failed daily product retries on the cache backoff, not on the 24 h
    // cadence measured from its last success.
    assert!(is_due(
        Some(now - chrono::Duration::seconds(60)),
        true,
        Some(now - chrono::Duration::seconds(1)),
        86_400,
        now
    ));
    assert!(!is_due(
        Some(now - chrono::Duration::seconds(60)),
        true,
        Some(now + chrono::Duration::seconds(480)),
        86_400,
        now
    ));
    // A successful daily product still waits a day.
    assert!(!is_due(
        Some(now - chrono::Duration::seconds(3_600)),
        false,
        None,
        86_400,
        now
    ));
}

#[test]
fn kp_3h_parses_naive_utc_and_keeps_observed_quality() {
    let rows = parse_kp_3h(KP_3H).expect("Kp 3h parses");
    assert_eq!(rows.len(), 59);
    assert_eq!(rows[0].product, P_KP_3H);
    assert_eq!(rows[0].component, "");
    assert_eq!(rows[0].valid_at, utc(2026, 11, 27, 0, 0, 0));
    assert_eq!(rows[0].value, 2.0);
    assert_eq!(rows[0].unit, "unitless");
    assert_eq!(rows[0].quality, "observed");
    assert_eq!(rows[0].raw["a_running"], 7);
    assert_eq!(rows[0].raw["station_count"], 8);

    let last = rows.last().unwrap();
    assert_eq!(last.valid_at, utc(2026, 12, 4, 6, 0, 0));
    assert_eq!(last.value, 3.33);
    assert!(
        rows.iter()
            .all(|row| row.valid_at.minute() == 0 && row.valid_at.second() == 0)
    );
}

#[test]
fn kp_1m_is_estimated_and_uses_a_distinct_product() {
    let rows = parse_kp_1m(KP_1M).expect("Kp 1m parses");
    assert_eq!(rows.len(), 359);
    assert!(rows.iter().all(|row| row.product == P_KP_1M));
    assert!(rows.iter().all(|row| row.quality == "estimated"));
    assert!(rows.iter().all(|row| (0.0..=9.0).contains(&row.value)));
    assert_eq!(rows[0].valid_at, utc(2026, 12, 4, 3, 22, 0));
    assert_eq!(rows[0].value, 0.33);
    assert_eq!(rows[0].raw["kp"], "0P");
    assert_eq!(rows.last().unwrap().valid_at, utc(2026, 12, 4, 9, 20, 0));
    assert_ne!(rows[0].product, P_KP_3H);
}

#[test]
fn kp_forecast_keeps_observed_estimated_and_predicted_rows_separate() {
    let rows = parse_kp_forecast(KP_FORECAST).expect("Kp forecast parses");
    assert_eq!(rows.len(), 81);
    assert!(rows.iter().all(|row| row.product == P_KP_FORECAST));
    assert_eq!(
        rows.iter().filter(|row| row.quality == "observed").count(),
        59
    );
    assert_eq!(
        rows.iter().filter(|row| row.quality == "estimated").count(),
        5
    );
    let predicted: Vec<_> = rows
        .iter()
        .filter(|row| row.quality == "predicted")
        .collect();
    assert_eq!(predicted.len(), 17);
    assert_eq!(
        predicted.last().unwrap().valid_at,
        utc(2026, 12, 7, 0, 0, 0)
    );
    assert!(
        rows.iter()
            .all(|row| row.quality != "observed" || row.product != P_KP_3H)
    );
}

#[test]
fn scales_parse_lead_days_issue_time_and_null_forecast_scales() {
    let rows = parse_scales(SCALES).expect("scales parse");
    assert_eq!(rows.len(), 5);
    let leads: Vec<i16> = rows.iter().map(|row| row.lead_day).collect();
    assert_eq!(leads, vec![-1, 0, 1, 2, 3]);
    let current = rows.iter().find(|row| row.lead_day == 0).unwrap();
    assert_eq!(
        current.valid_on,
        NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
    );
    assert_eq!(current.issued_at, Some(utc(2026, 12, 4, 9, 22, 0)));
    assert_eq!(current.r_scale, Some(0));
    assert_eq!(current.r_text.as_deref(), Some("none"));
    assert_eq!(current.s_scale, Some(0));
    assert_eq!(current.g_scale, Some(0));

    let day_one = rows.iter().find(|row| row.lead_day == 1).unwrap();
    assert_eq!(day_one.r_scale, None);
    assert_eq!(day_one.r_minor_prob, Some(25.0));
    assert_eq!(day_one.r_major_prob, Some(5.0));
    assert_eq!(day_one.s_prob, Some(1.0));
    assert_eq!(day_one.g_scale, Some(0));

    let day_two = rows.iter().find(|row| row.lead_day == 2).unwrap();
    assert_eq!(day_two.g_scale, Some(1));
    assert_eq!(day_two.g_text.as_deref(), Some("minor"));
    assert_eq!(
        day_two.valid_on,
        NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()
    );
}

#[test]
fn alerts_parse_utc_issue_times_codes_and_serials() {
    let rows = parse_alerts(ALERTS).expect("alerts parse");
    assert_eq!(rows.len(), 12);
    let first = rows
        .iter()
        .filter(|row| row.product_id == "K04W")
        .max_by_key(|row| row.issue_datetime)
        .expect("the latest K04W warning");
    assert_eq!(
        first.issue_datetime,
        utc(2026, 12, 4, 4, 30, 3) + chrono::Duration::milliseconds(690)
    );
    assert_eq!(first.message_code.as_deref(), Some("WARK04"));
    assert_eq!(first.serial_number.as_deref(), Some("5460"));
    assert!(first.message.contains("Geomagnetic K-index of 4 expected"));
    assert!(rows.iter().all(|row| !row.message.is_empty()));
    assert!(rows.iter().all(|row| !row.product_id.is_empty()));
}

#[test]
fn wind_1m_keeps_active_rows_and_labels_nonzero_quality() {
    let rows = parse_wind_1m(WIND_1M).expect("wind 1m parses");
    assert_eq!(product(&rows, P_SOLAR_WIND_SPEED).len(), 140);
    assert_eq!(product(&rows, P_SOLAR_WIND_DENSITY).len(), 140);
    assert!(
        rows.iter()
            .all(|row| (0.0..=3000.0).contains(&row.value) || row.product == P_SOLAR_WIND_DENSITY)
    );
    assert!(
        rows.iter()
            .filter(|row| row.product == P_SOLAR_WIND_DENSITY)
            .all(|row| (0.0..=1000.0).contains(&row.value))
    );
    assert!(rows.iter().all(|row| row.product != P_IMF_BT));

    assert!(
        rows.iter()
            .all(|row| row.raw["active"] == Value::Bool(true)),
        "inactive spacecraft rows are dropped"
    );
    let active = rows
        .iter()
        .find(|row| row.product == P_SOLAR_WIND_SPEED && row.valid_at == utc(2026, 12, 4, 9, 10, 0))
        .expect("the 09:10 SOLAR1 wind row");
    assert_eq!(active.value, 548.5);
    assert_eq!(active.raw["source"], "SOLAR1");

    let degraded = mutate(WIND_1M, |value| {
        let row = value
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["active"] == Value::Bool(true))
            .unwrap();
        row["overall_quality"] = Value::from(3);
    });
    let rows = parse_wind_1m(&degraded).expect("degraded wind parses");
    assert!(
        rows.iter().any(|row| row.quality == "preliminary"),
        "a non-zero overall_quality is labelled preliminary"
    );
}

#[test]
fn mag_1m_parses_bt_and_southward_bz_kept_signed() {
    let rows = parse_mag_1m(MAG_1M).expect("mag 1m parses");
    assert_eq!(product(&rows, P_IMF_BT).len(), 142);
    assert_eq!(product(&rows, P_IMF_BZ_GSM).len(), 142);
    assert!(rows.iter().all(|row| row.unit == "nT"));
    assert!(rows.iter().all(|row| (-200.0..=200.0).contains(&row.value)));
    let latest = rows
        .iter()
        .filter(|row| row.product == P_IMF_BZ_GSM)
        .max_by_key(|row| row.valid_at)
        .expect("a Bz row");
    assert_eq!(latest.valid_at, utc(2026, 12, 4, 9, 20, 0));
    assert_eq!(latest.value, 1.83);
    assert_eq!(latest.raw["source"], "SOLAR1");
}

#[test]
fn xrays_1d_parse_both_energy_channels_and_skip_non_positive_flux() {
    let rows = parse_xrays_1d(XRAY_1D).expect("xrays parse");
    assert_eq!(rows.len(), 286);
    assert!(rows.iter().all(|row| row.product == P_XRAY_FLUX));
    assert!(rows.iter().all(|row| row.unit == "W/m^2"));
    assert!(rows.iter().all(|row| row.quality == "observed"));
    let mut channels: Vec<&str> = rows.iter().map(|row| row.component.as_str()).collect();
    channels.sort_unstable();
    channels.dedup();
    assert_eq!(channels, vec!["0.05-0.4nm", "0.1-0.8nm"]);
    assert!(
        rows.iter()
            .all(|row| row.value > 0.0 && row.value.is_finite())
    );

    let cleaned = mutate(XRAY_1D, |value| {
        let row = value.as_array_mut().unwrap().first_mut().unwrap();
        row["flux"] = Value::from(0.0);
    });
    let rows = parse_xrays_1d(&cleaned).expect("cleaned xrays parse");
    assert_eq!(rows.len(), 285, "a zero flux is not a measurement");
}

#[test]
fn proton_1d_parses_all_thresholds_and_rejects_negative_flux() {
    let rows = parse_protons_1d(PROTON_1D).expect("protons parse");
    assert_eq!(rows.len(), 384);
    assert!(rows.iter().all(|row| row.product == P_PROTON_FLUX));
    assert!(rows.iter().all(|row| row.unit == "pfu"));
    let mut thresholds: Vec<&str> = rows.iter().map(|row| row.component.as_str()).collect();
    thresholds.sort_unstable();
    thresholds.dedup();
    assert_eq!(
        thresholds,
        vec![
            ">=1 MeV",
            ">=10 MeV",
            ">=100 MeV",
            ">=30 MeV",
            ">=5 MeV",
            ">=50 MeV",
            ">=500 MeV",
            ">=60 MeV"
        ]
    );
    assert!(rows.iter().all(|row| row.value >= 0.0));

    let cleaned = mutate(PROTON_1D, |value| {
        let row = value.as_array_mut().unwrap().first_mut().unwrap();
        row["flux"] = Value::from(-1.0);
    });
    let rows = parse_protons_1d(&cleaned).expect("cleaned protons parse");
    assert_eq!(rows.len(), 383, "a negative flux is not a measurement");
}

#[test]
fn f107_products_parse_daily_and_summary_shapes() {
    let daily = parse_f107_30d(F107_30D).expect("F10.7 30-day parses");
    assert_eq!(daily.len(), 30);
    assert!(daily.iter().all(|row| row.product == P_F107));
    assert!(daily.iter().all(|row| row.component == "2800MHz"));
    assert!(daily.iter().all(|row| row.unit == "sfu"));
    assert_eq!(daily[0].valid_at, utc(2026, 11, 4, 20, 0, 0));
    assert_eq!(daily[0].value, 111.0);
    assert_eq!(daily.last().unwrap().valid_at, utc(2026, 12, 3, 20, 0, 0));
    assert_eq!(daily.last().unwrap().value, 127.0);

    let summary = parse_f107_summary(F107_SUMMARY).expect("F10.7 summary parses");
    assert_eq!(summary.len(), 1);
    assert_eq!(summary[0].product, P_F107);
    assert_eq!(summary[0].value, 127.0);
    assert_eq!(summary[0].valid_at, utc(2026, 12, 3, 20, 0, 0));
}

#[test]
fn solar_cycle_skips_minus_one_sentinels() {
    let rows = parse_solar_cycle(SOLAR_CYCLE).expect("solar cycle parses");
    assert_eq!(rows.len(), 6_924);
    assert!(rows.iter().all(|row| row.component == "monthly"));
    assert!(rows.iter().all(|row| row.value >= 0.0));

    let oldest: Vec<_> = rows
        .iter()
        .filter(|row| row.valid_at == utc(1749, 1, 1, 0, 0, 0))
        .collect();
    assert_eq!(oldest.len(), 1, "smoothed/F10.7 sentinels are omitted");
    assert_eq!(oldest[0].product, P_SOLAR_CYCLE_SSN);
    assert_eq!(oldest[0].value, 96.7);

    let latest: Vec<_> = rows
        .iter()
        .filter(|row| row.valid_at == utc(2026, 11, 1, 0, 0, 0))
        .collect();
    assert_eq!(latest.len(), 2, "ssn and f10.7; smoothed is still -1");
    let ssn = latest
        .iter()
        .find(|row| row.product == P_SOLAR_CYCLE_SSN)
        .unwrap();
    assert_eq!(ssn.value, 67.0);
    let f107 = latest
        .iter()
        .find(|row| row.product == P_SOLAR_CYCLE_F107)
        .unwrap();
    assert_eq!(f107.value, 110.13);
    assert_eq!(f107.unit, "sfu");
}

#[test]
fn dst_parses_hourly_negative_values() {
    let rows = parse_dst(DST).expect("Dst parses");
    assert_eq!(rows.len(), 167);
    assert!(rows.iter().all(|row| row.product == "dst"));
    assert!(rows.iter().all(|row| row.unit == "nT"));
    assert_eq!(rows[0].valid_at, utc(2026, 11, 27, 10, 0, 0));
    assert_eq!(rows[0].value, 8.0);
    assert_eq!(rows.last().unwrap().valid_at, utc(2026, 12, 4, 8, 0, 0));
    assert_eq!(rows.last().unwrap().value, -5.0);
}

#[test]
fn drap_haf_parses_the_full_grid_and_computes_the_poland_bbox() {
    let grid = parse_drap_haf(std::str::from_utf8(DRAP).unwrap()).expect("D-RAP parses");
    assert_eq!(grid.valid_at, utc(2026, 12, 4, 9, 31, 0));
    assert_eq!(grid.rows, 90);
    assert_eq!(grid.cols, 90);
    assert_eq!(grid.values.len(), 8_100);
    assert_eq!(grid.lat_min, -89.0);
    assert_eq!(grid.lat_max, 89.0);
    assert_eq!(grid.lon_min, -178.0);
    assert_eq!(grid.lon_max, 178.0);
    assert_eq!(grid.lat_step, 2.0);
    assert_eq!(grid.lon_step, 4.0);
    assert_eq!(grid.grid_order, "lat_desc_lon_asc");
    assert_eq!(grid.values[0], 0.0, "row 0 is 89N");
    assert_eq!(
        grid.values[89 * 90],
        1.3,
        "row 89 starts at 89S and is stored row-major"
    );
    assert_eq!(grid.bbox_max, Some(1.1));
    assert!((grid.bbox_mean.unwrap() - 0.925).abs() < 1e-12);
    assert!(
        grid.values
            .iter()
            .all(|value| (0.0..=100.0).contains(value))
    );
    assert_eq!(
        grid.xray_message.as_deref(),
        Some("Normal X-ray Background")
    );
    assert_eq!(
        grid.proton_message.as_deref(),
        Some("Normal Proton Background")
    );
}

#[test]
fn drap_haf_rejects_row_count_header_value_and_timestamp_changes() {
    let text = std::str::from_utf8(DRAP).unwrap();

    let mut lines: Vec<&str> = text.lines().collect();
    let data_start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("89 |"))
        .expect("first data row");
    lines.remove(data_start + 10);
    assert!(
        parse_drap_haf(&lines.join("\n")).is_err(),
        "a missing grid row must reject the whole product"
    );

    let bad_header = text.replacen("      -178 -174", "      -176 -174", 1);
    assert!(
        parse_drap_haf(&bad_header).is_err(),
        "a changed longitude header must reject the whole product"
    );

    let bad_value = text.replacen("\n-89 |  1.3", "\n-89 |  101.0", 1);
    assert!(
        parse_drap_haf(&bad_value).is_err(),
        "an out-of-range HAF must reject the whole product"
    );

    let bad_time = text.replace(
        "# Product Valid At : 2026-12-04 09:31 UTC",
        "# Product Valid At : not-a-time",
    );
    assert!(
        parse_drap_haf(&bad_time).is_err(),
        "a missing valid time must reject the whole product"
    );
}

#[test]
fn summary_parsers_store_scalar_values_with_units() {
    let speed = parse_wind_summary(WIND_SUMMARY).expect("wind summary parses");
    assert_eq!(speed.len(), 1);
    assert_eq!(speed[0].product, P_SOLAR_WIND_SPEED);
    assert_eq!(speed[0].value, 558.0);
    assert_eq!(speed[0].unit, "km/s");
    assert_eq!(speed[0].valid_at, utc(2026, 12, 4, 9, 19, 0));

    let mag = parse_mag_summary(MAG_SUMMARY).expect("mag summary parses");
    assert_eq!(product(&mag, P_IMF_BT).len(), 1);
    assert_eq!(product(&mag, P_IMF_BZ_GSM).len(), 1);
    assert_eq!(
        product(&mag, P_IMF_BZ_GSM)[0].valid_at,
        utc(2026, 12, 4, 9, 19, 0)
    );
    assert!(mag.iter().all(|row| row.unit == "nT"));
}

#[test]
fn xray_latest_emits_current_flux_and_latest_flare_rows() {
    let rows = parse_xray_latest(XRAY_LATEST).expect("latest flare parses");
    assert_eq!(rows.len(), 2);

    let flux = rows
        .iter()
        .find(|row| row.product == P_XRAY_FLUX)
        .expect("current flux row");
    assert_eq!(flux.component, "0.1-0.8nm");
    assert_eq!(flux.valid_at, utc(2026, 12, 4, 9, 26, 0));
    assert_eq!(flux.raw["current_class"], "B7.6");

    let flare = rows
        .iter()
        .find(|row| row.product == P_XRAY_FLARE)
        .expect("latest flare row");
    assert_eq!(flare.component, "0.1-0.8nm");
    assert_eq!(flare.valid_at, utc(2026, 12, 4, 1, 26, 0));
    assert_eq!(flare.issued_at, Some(utc(2026, 12, 4, 9, 26, 0)));
    assert_eq!(flare.value, 8.522732741766958e-7);
}

#[test]
fn observed_and_forecast_products_are_never_the_same_name() {
    let observed = parse_kp_3h(KP_3H).expect("Kp 3h parses");
    let estimated = parse_kp_1m(KP_1M).expect("Kp 1m parses");
    let forecast = parse_kp_forecast(KP_FORECAST).expect("Kp forecast parses");
    assert!(observed.iter().all(|row| row.product == P_KP_3H));
    assert!(estimated.iter().all(|row| row.product == P_KP_1M));
    assert!(forecast.iter().all(|row| row.product == P_KP_FORECAST));
    assert_ne!(observed[0].product, estimated[0].product);
    assert_ne!(observed[0].product, forecast[0].product);
    assert_ne!(estimated[0].product, forecast[0].product);

    // Keep the observation-product names referenced so a future rename breaks
    // this contract test rather than silently changing rows downstream.
    for name in [
        P_ALERTS,
        P_SCALES,
        P_SOLAR_WIND_SPEED,
        P_SOLAR_WIND_DENSITY,
        P_IMF_BT,
        P_IMF_BZ_GSM,
        P_XRAY_FLUX,
        P_XRAY_FLARE,
        P_PROTON_FLUX,
        P_F107,
        P_SOLAR_CYCLE_SSN,
        P_SOLAR_CYCLE_F107,
        P_DRAP_HAF_MAX,
        P_DRAP_HAF_MEAN,
    ] {
        assert!(!name.is_empty());
    }
}
