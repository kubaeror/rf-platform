//! GIOŚ station-list and air-quality-index parser tests.
//!
//! The fixtures are byte-for-byte copies of the captured v1 JSON-LD probes
//! (see `fixtures/gios/manifest.json`). No test in this file touches the
//! network.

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
fn station_page_parses_live_polish_fields() {
    let page = parse_station_page(include_bytes!("fixtures/gios/stations_page.json"))
        .expect("the captured station-list fixture is valid");
    assert_eq!(page.total_pages, 1);
    assert_eq!(page.stations.len(), 288, "the live probe has 288 stations");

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

    let czerniawa = station(&page, "11");
    assert_eq!(czerniawa.name, "Czerniawa");
    assert_eq!(czerniawa.location, Some((50.912475, 15.31219)));
}

#[test]
fn station_parser_flags_unusable_coordinates_and_widened_east_border() {
    let body = serde_json::to_vec(&json!([
        {
            "Identyfikator stacji": 900001,
            "Nazwa stacji": "Station at zero coordinates",
            "WGS84 φ N": "0.000000",
            "WGS84 λ E": "0.000000",
        },
        {
            "Identyfikator stacji": 900002,
            "Nazwa stacji": "Station without coordinates",
        },
        {
            "Identyfikator stacji": 900003,
            "Nazwa stacji": "Vienna",
            "WGS84 φ N": "48.208174",
            "WGS84 λ E": "16.373819",
        },
        {
            "Identyfikator stacji": 900004,
            "Nazwa stacji": "Eastern border",
            "WGS84 φ N": "51.000000",
            "WGS84 λ E": "24.150000",
        },
    ]))
    .unwrap();
    let page = parse_station_page(&body).expect("a bare JSON array is accepted");
    assert_eq!(page.total_pages, 1);

    for external_id in ["900001", "900002", "900003"] {
        let invalid = station(&page, external_id);
        assert_eq!(
            invalid.location, None,
            "0,0, missing, and out-of-Poland coordinates are not usable points"
        );
        assert_eq!(invalid.location_precision(), "UNKNOWN");
    }

    let eastern = station(&page, "900004");
    assert_eq!(
        eastern.location,
        Some((51.0, 24.15)),
        "the Poland clip was widened to 24.2E"
    );
    assert_eq!(eastern.location_precision(), "EXACT");
}

#[test]
fn station_parser_accepts_a_bare_array_and_reports_pagination() {
    let duplicate = serde_json::to_vec(&json!([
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
    let page = parse_station_page(&duplicate).expect("a bare JSON array is accepted");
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
    // The load-bearing spelling difference in the live v1 payload: the
    // category key uses ż (U+017C), while value/date keys use ź (U+017A).
    let raw = include_str!("fixtures/gios/index_normal.json");
    assert!(raw.contains("Nazwa kategorii indeksu dla wskażnika PM10"));
    assert!(
        !raw.contains("Nazwa kategorii indeksu dla wskaźnika PM10"),
        "the fixture must keep the live ż spelling"
    );

    let index = parse_index("52", include_bytes!("fixtures/gios/index_normal.json"))
        .expect("the index fixture is valid");
    assert_eq!(index.station_id, "52");
    assert_eq!(index.value, Some(1.0));
    assert_eq!(index.category.as_deref(), Some("Dobry"));
    assert!(!index.no_data);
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
    assert_eq!(
        pm10.category.as_deref(),
        Some("Dobry"),
        "the live ż category key must be read"
    );
    assert_eq!(pm10.value, Some(1.0));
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
    assert_eq!(co.category, None, "CO is absent from the live probe");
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
    assert_eq!(pm25.detail["category"], "Dobry");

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
fn index_missing_fixture_marks_null_sub_indices() {
    let index = parse_index("11", include_bytes!("fixtures/gios/index_missing.json"))
        .expect("the captured index-11 fixture is valid");
    assert_eq!(index.station_id, "11");
    assert_eq!(index.value, Some(0.0));
    assert_eq!(index.category.as_deref(), Some("Bardzo dobry"));
    assert!(!index.no_data);
    assert_eq!(
        index.calculated_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 20, 23).unwrap())
    );
    assert_eq!(index.status, Some(true));
    assert_eq!(index.sub_indices.len(), SUB_INDEX_POLLUTANTS.len());

    let pm10 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "PM10")
        .unwrap();
    assert_eq!(pm10.value, Some(0.0));
    assert_eq!(pm10.category.as_deref(), Some("Bardzo dobry"));

    for pollutant in ["PM2.5", "SO2"] {
        let missing = index
            .sub_indices
            .iter()
            .find(|sub| sub.pollutant == pollutant)
            .unwrap_or_else(|| panic!("missing {pollutant} sub-index"));
        assert_eq!(missing.value, None);
        assert_eq!(missing.category, None);
    }

    let rows = current_values(&index);
    let aqi = rows.iter().find(|row| row.variable == "aqi").unwrap();
    assert_eq!(aqi.value, Some(0.0));
    assert_eq!(aqi.quality, "OK");
    let pm25 = rows.iter().find(|row| row.variable == "aqi_pm2_5").unwrap();
    assert_eq!(pm25.value, None);
    assert_eq!(pm25.quality, "MISSING");
}

#[test]
fn minus_one_overall_and_nonexistent_dst_are_missing() {
    let body = serde_json::to_vec(&json!({
        "@context": {
            "AqIndex": { "@id": "https://api.gios.gov.pl/pjp-api/v1/rest/aqindex/getIndex" }
        },
        "AqIndex": {
            "Identyfikator stacji pomiarowej": 900010,
            "Data wykonania obliczeń indeksu": "2026-03-29 02:30:00",
            "Wartość indeksu": -1,
            "Nazwa kategorii indeksu": null,
            "Data danych źródłowych, z których policzono wartość indeksu dla wskażnika st": null,
            "Data wykonania obliczeń indeksu dla wskaźnika PM10": "2026-03-29 02:30:00",
            "Wartość indeksu dla wskaźnika PM10": -1,
            "Nazwa kategorii indeksu dla wskażnika PM10": null,
            "Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika PM10": null
        },
        "totalPages": 1
    }))
    .unwrap();
    let index = parse_index("900010", &body).expect("a -1 index is valid JSON");
    assert_eq!(index.value, None, "-1 is missing, not 0");
    assert_eq!(index.category, None);
    assert!(!index.no_data);
    assert_eq!(
        index.calculated_at, None,
        "2026-03-29 02:30 is a nonexistent Europe/Warsaw DST time"
    );

    let pm10 = index
        .sub_indices
        .iter()
        .find(|sub| sub.pollutant == "PM10")
        .unwrap();
    assert_eq!(pm10.value, None);
    assert_eq!(pm10.calculated_at, None);

    let rows = current_values(&index);
    let aqi = rows.iter().find(|row| row.variable == "aqi").unwrap();
    assert_eq!(aqi.value, None);
    assert_eq!(aqi.quality, "MISSING");
    assert!(aqi.detail["category"].is_null());
}

#[test]
fn manual_no_data_is_missing_not_data() {
    let index = parse_index(
        "276",
        include_bytes!("fixtures/gios/index_manual_error.json"),
    )
    .expect("API-ERR-100003 is expected no-data, not a transport failure");
    assert!(
        index.no_data,
        "the manual-only station is classified no-data"
    );
    assert_eq!(index.value, None);
    assert_eq!(index.category, None);
    assert_eq!(index.calculated_at, None);
    assert_eq!(index.status, None);
    assert_eq!(index.critical, None);
    assert_eq!(index.sub_indices.len(), SUB_INDEX_POLLUTANTS.len());
    assert!(
        index.sub_indices.iter().all(|sub| sub.value.is_none()
            && sub.category.is_none()
            && sub.calculated_at.is_none()),
        "no error-body field may leak into the data fields"
    );
    assert_eq!(index.raw["error_code"], "API-ERR-100003");

    let rows = current_values(&index);
    assert_eq!(rows.len(), 1 + SUB_INDEX_POLLUTANTS.len());
    assert!(
        rows.iter()
            .all(|row| row.value.is_none() && row.quality == "MISSING"),
        "manual no-data is stored as MISSING"
    );

    let error = parse_stations(include_bytes!("fixtures/gios/index_manual_error.json"))
        .expect_err("an error body is never a station list");
    assert!(
        error.to_string().contains("API-ERR-100003"),
        "unexpected error: {error}"
    );

    let unknown = serde_json::to_vec(&json!({
        "error_code": "API-ERR-999999",
        "error_result": "unexpected",
        "error_reason": "unknown failure",
    }))
    .unwrap();
    let error = parse_index("276", &unknown)
        .expect_err("only the documented manual-no-data code is no-data");
    assert!(
        error.to_string().contains("API-ERR-999999"),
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
