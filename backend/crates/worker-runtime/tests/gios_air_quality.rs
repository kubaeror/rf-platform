//! GIOŚ station-list and air-quality-index parser tests.
//!
//! The fixtures are static snapshots of the v1 JSON-LD responses. No test in
//! this file touches the network.

use chrono::{TimeZone, Utc};
use serde_json::json;
use worker_runtime::sources::gios_air_quality::{
    SUB_INDEX_POLLUTANTS, current_values, parse_index, parse_station_page, parse_stations,
    parse_warsaw_local,
};

fn station<'a>(
    page: &'a worker_runtime::sources::gios_air_quality::StationPage,
    external_id: &str,
) -> &'a worker_runtime::sources::gios_air_quality::GiosStation {
    page.stations
        .iter()
        .find(|station| station.external_id == external_id)
        .unwrap_or_else(|| panic!("missing station {external_id}"))
}

#[test]
fn station_page_parses_polish_fields_and_invalid_coordinates() {
    let page = parse_station_page(include_bytes!("fixtures/gios/stations_page.json"))
        .expect("the station fixture is valid");
    assert_eq!(page.total_pages, 1);
    assert_eq!(
        page.stations.len(),
        4,
        "the duplicate station 52 is collapsed"
    );

    let legnica = station(&page, "52");
    assert_eq!(legnica.code.as_deref(), Some("DsLegAlRzecz"));
    assert_eq!(legnica.name, "Legnica, Al. Rzeczypospolitej");
    assert_eq!(legnica.city.as_deref(), Some("Legnica"));
    assert_eq!(legnica.voivodeship.as_deref(), Some("DOLNOŚLĄSKIE"));
    assert_eq!(
        legnica.address.as_deref(),
        Some("Al. Rzeczypospolitej 10/12")
    );
    assert_eq!(legnica.location, Some((51.204503, 16.180513)));
    assert_eq!(legnica.location_precision(), "EXACT");

    for external_id in ["900001", "900002", "900003"] {
        let invalid = station(&page, external_id);
        assert_eq!(
            invalid.location, None,
            "0,0, missing, and out-of-Poland coordinates are not usable points"
        );
        assert_eq!(invalid.location_precision(), "UNKNOWN");
    }
}

#[test]
fn station_parser_accepts_a_bare_array_and_reports_pagination() {
    let bare = serde_json::to_vec(&json!([
        {
            "Identyfikator stacji": 52,
            "Nazwa stacji": "Legnica",
            "WGS84 φ N": "51.204503",
            "WGS84 λ E": "16.180513",
        },
        {
            "Identyfikator stacji": 52,
            "Nazwa stacji": "Legnica duplicate",
            "WGS84 φ N": "51.204503",
            "WGS84 λ E": "16.180513",
        },
    ]))
    .unwrap();
    let page = parse_station_page(&bare).expect("a bare JSON array is accepted");
    assert_eq!(page.total_pages, 1);
    assert_eq!(page.stations.len(), 1, "the last duplicate row wins");
    assert_eq!(page.stations[0].name, "Legnica duplicate");

    let paginated = serde_json::to_vec(&json!({
        "Lista stacji pomiarowych": [{
            "Identyfikator stacji": 52,
            "Nazwa stacji": "Legnica",
            "WGS84 φ N": "51.204503",
            "WGS84 λ E": "16.180513",
        }],
        "totalPages": 3,
    }))
    .unwrap();
    let page = parse_station_page(&paginated).unwrap();
    assert_eq!(page.total_pages, 3);
    assert_eq!(
        parse_stations(&paginated).unwrap().len(),
        1,
        "parse_stations exposes only the rows"
    );
}

#[test]
fn index_normal_fixture_parses_overall_and_sub_indices() {
    let index = parse_index("52", include_bytes!("fixtures/gios/index_normal.json"))
        .expect("the index fixture is valid");
    assert_eq!(index.station_id, "52");
    assert_eq!(index.value, Some(1.0));
    assert_eq!(index.category.as_deref(), Some("Dobry"));
    assert_eq!(
        index.calculated_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 20, 23).unwrap())
    );
    assert_eq!(
        index.source_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 0, 0).unwrap())
    );
    assert_eq!(index.status, Some(true));
    assert_eq!(index.critical.as_deref(), Some("PYL"));
    assert_eq!(index.sub_indices.len(), SUB_INDEX_POLLUTANTS.len());

    let pm10 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "PM10")
        .expect("PM10 sub-index");
    assert_eq!(pm10.value, Some(1.0));
    assert_eq!(pm10.category.as_deref(), Some("Dobry"));
    assert_eq!(
        pm10.calculated_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 20, 23).unwrap())
    );
    assert_eq!(
        pm10.source_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 0, 0).unwrap())
    );

    let co = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "CO")
        .expect("the missing CO sub-index is still present");
    assert_eq!(co.value, None);
    assert_eq!(co.category, None);
}

#[test]
fn current_values_store_aqi_and_each_sub_index_with_missing_quality() {
    let index = parse_index("52", include_bytes!("fixtures/gios/index_normal.json")).unwrap();
    let rows = current_values(&index);
    assert_eq!(rows.len(), 1 + SUB_INDEX_POLLUTANTS.len());

    let aqi = rows
        .iter()
        .find(|row| row.variable == "aqi")
        .expect("overall AQI row");
    assert_eq!(aqi.value, Some(1.0));
    assert_eq!(aqi.unit, "index");
    assert_eq!(aqi.quality, "OK");
    assert_eq!(
        aqi.observed_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 20, 23).unwrap())
    );
    assert_eq!(aqi.detail["category"], "Dobry");
    assert_eq!(aqi.detail["critical"], "PYL");

    let pm10 = rows
        .iter()
        .find(|row| row.variable == "aqi_pm10")
        .expect("PM10 row");
    assert_eq!(pm10.value, Some(1.0));
    assert_eq!(pm10.unit, "index");
    assert_eq!(pm10.quality, "OK");
    assert_eq!(pm10.detail["category"], "Dobry");

    let pm25 = rows
        .iter()
        .find(|row| row.variable == "aqi_pm2_5")
        .expect("PM2.5 row uses a query-safe variable name");
    assert_eq!(pm25.value, Some(1.0));
    assert_eq!(pm25.quality, "OK");

    for variable in ["aqi_co", "aqi_c6h6"] {
        let missing = rows
            .iter()
            .find(|row| row.variable == variable)
            .unwrap_or_else(|| panic!("missing {variable} row"));
        assert_eq!(missing.value, None);
        assert_eq!(missing.unit, "index");
        assert_eq!(missing.quality, "MISSING");
        assert!(missing.detail["category"].is_null());
    }
}

#[test]
fn index_missing_fixture_marks_missing_and_rejects_nonexistent_dst() {
    let index = parse_index("900010", include_bytes!("fixtures/gios/index_missing.json"))
        .expect("the missing fixture is valid");
    assert_eq!(index.value, None, "-1 is missing, not 0");
    assert_eq!(index.category, None);
    assert_eq!(
        index.calculated_at, None,
        "2026-03-29 02:30 is a nonexistent Europe/Warsaw DST time"
    );
    assert_eq!(index.status, Some(false));
    assert_eq!(index.sub_indices.len(), SUB_INDEX_POLLUTANTS.len());

    let pm10 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "PM10")
        .unwrap();
    assert_eq!(pm10.value, None);
    assert_eq!(pm10.calculated_at, None);

    let no2 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "NO2")
        .unwrap();
    assert_eq!(no2.value, Some(2.0));
    assert_eq!(no2.category.as_deref(), Some("Umiarkowany"));
    assert_eq!(
        no2.calculated_at,
        Some(Utc.with_ymd_and_hms(2026, 3, 29, 1, 0, 0).unwrap())
    );
    assert_eq!(
        no2.source_at,
        Some(Utc.with_ymd_and_hms(2026, 3, 29, 0, 0, 0).unwrap())
    );

    let rows = current_values(&index);
    let aqi = rows.iter().find(|row| row.variable == "aqi").unwrap();
    assert_eq!(aqi.value, None);
    assert_eq!(aqi.quality, "MISSING");
    assert!(aqi.detail["category"].is_null());
    let no2 = rows.iter().find(|row| row.variable == "aqi_no2").unwrap();
    assert_eq!(no2.value, Some(2.0));
    assert_eq!(no2.quality, "OK");
}

#[test]
fn manual_error_bodies_are_rejected_not_treated_as_data() {
    let error = parse_index(
        "276",
        include_bytes!("fixtures/gios/index_manual_error.json"),
    )
    .expect_err("an error body is not an index");
    assert!(
        error.to_string().contains("API-ERR-100003"),
        "unexpected error: {error}"
    );

    let error = parse_stations(include_bytes!("fixtures/gios/index_manual_error.json"))
        .expect_err("an error body is not a station list");
    assert!(
        error.to_string().contains("API-ERR-100003"),
        "unexpected error: {error}"
    );
}

#[test]
fn index_station_id_mismatch_is_rejected() {
    let error = parse_index("11", include_bytes!("fixtures/gios/index_normal.json"))
        .expect_err("an index for another station must not be accepted");
    assert!(
        error.to_string().contains("52"),
        "unexpected error: {error}"
    );
}

#[test]
fn index_out_of_range_values_are_missing() {
    let body = serde_json::to_vec(&json!({
        "AqIndex": {
            "Identyfikator stacji pomiarowej": 1,
            "Data wykonania obliczeń indeksu": "2026-12-04 10:20:23",
            "Wartość indeksu": 6,
            "Nazwa kategorii indeksu": "Unknown",
            "Wartość indeksu dla wskaźnika PM10": 4,
        }
    }))
    .unwrap();
    let index = parse_index("1", &body).unwrap();
    assert_eq!(index.value, None, "the AQI scale is 0..=5");
    let pm10 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "PM10")
        .unwrap();
    assert_eq!(pm10.value, Some(4.0));
}

#[test]
fn warsaw_local_time_handles_dst_edges_deterministically() {
    let utc = |year, month, day, hour, minute, second| {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
            .unwrap()
    };

    assert_eq!(
        parse_warsaw_local("2026-12-04 10:20:23"),
        Some(utc(2026, 12, 4, 9, 20, 23)),
        "winter local time is UTC+1"
    );
    assert_eq!(
        parse_warsaw_local("2026-03-29 02:30:00"),
        None,
        "the spring-forward gap is rejected"
    );
    assert_eq!(
        parse_warsaw_local("2026-03-29 03:00:00"),
        Some(utc(2026, 3, 29, 1, 0, 0)),
        "the first summer time instant is UTC+2"
    );
    assert_eq!(
        parse_warsaw_local("2026-10-25 02:30:00"),
        Some(utc(2026, 10, 25, 0, 30, 0)),
        "the fall-back ambiguity deterministically chooses the earlier instant"
    );
    assert_eq!(parse_warsaw_local("not a timestamp"), None);
}
