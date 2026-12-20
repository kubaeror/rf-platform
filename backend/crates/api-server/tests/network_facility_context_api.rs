//! Wave 7 facility energy/context detail and facility-depth analytics API
//! tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_facility_context_api -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_facility_context::{
    ANALYTICS, ENERGY_EMPTY_NOTICE, ENERGY_SOURCE, ENERGY_SOURCE_ALT, ENERGY_SOURCE_UNKNOWN_META,
    FACILITIES, OSM_GRID_NOTICE, SOURCES, WRI_POWER_PLANT_NOTICE,
    assert_no_facility_context_forbidden, detail_uri, get, get_error, get_json, insert_context,
    insert_energy, logged_in, seed,
};

const IP: &str = "198.51.100.264";
const ADMIN_PASSWORD: &str = "network facility context password";

const DETAIL_KEYS: [&str; 5] = ["attributions", "context", "energy", "facility", "notices"];

const FACILITY_KEYS: [&str; 19] = [
    "carrier_count",
    "city_id",
    "city_name",
    "country_code",
    "declared_ixp_port_count",
    "declared_ixp_speed_mbps",
    "facility_type",
    "fetched_at",
    "id",
    "ix_count",
    "lat",
    "location_precision",
    "lon",
    "name",
    "net_count",
    "operational_ixp_speed_mbps",
    "operator_name",
    "source_key",
    "status",
];

const ENERGY_KEYS: [&str; 7] = [
    "metric",
    "period_year",
    "provenance",
    "source_key",
    "source_url",
    "unit",
    "value",
];

const CONTEXT_KEYS: [&str; 6] = [
    "context_type",
    "period_year",
    "provenance",
    "source_key",
    "unit",
    "value",
];

const ATTRIBUTION_KEYS: [&str; 4] = ["attribution", "license", "source_key", "terms_url"];

const ANALYTICS_KEYS: [&str; 9] = [
    "available",
    "by_country",
    "by_source",
    "context_metrics",
    "energy_metrics",
    "gated",
    "generated_at",
    "notices",
    "reported_facilities",
];

const METRIC_KEYS: [&str; 8] = [
    "count",
    "max",
    "median",
    "metric",
    "min",
    "period_max",
    "source_breakdown",
    "unit",
];

const BREAKDOWN_KEYS: [&str; 2] = ["count", "source_key"];

const COUNTRY_KEYS: [&str; 5] = [
    "context_values",
    "country_code",
    "country_name_pl",
    "energy_values",
    "reported_facilities",
];

const SOURCE_KEYS: [&str; 4] = [
    "context_values",
    "data_available",
    "energy_values",
    "source_key",
];

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected, "unexpected keys in {value}");
}

fn row_for<'a>(rows: &'a [Value], field: &str, value: &str) -> &'a Value {
    rows.iter()
        .find(|row| row[field] == value)
        .unwrap_or_else(|| panic!("missing row {field}={value}: {rows:?}"))
}

fn metric_row<'a>(rows: &'a [Value], metric: &str) -> &'a Value {
    row_for(rows, "metric", metric)
}

fn breakdown_row<'a>(metric: &'a Value, source_key: &str) -> &'a Value {
    metric["source_breakdown"]
        .as_array()
        .expect("source_breakdown")
        .iter()
        .find(|row| row["source_key"] == source_key)
        .unwrap_or_else(|| panic!("missing breakdown {source_key}: {metric}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_context_endpoints_require_auth_reject_as_of_and_validate(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();
    for uri in [detail_uri(1), ANALYTICS.to_string()] {
        let response = get(&app, &uri, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = common::body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-api-admin",
        ADMIN_PASSWORD,
    )
    .await;

    // Before any energy/context rows exist the analytics report is explicitly
    // unavailable/gated with empty lists and the no-energy notice.
    let response = get(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let empty = common::body_json(response).await;
    assert_no_facility_context_forbidden(&empty);
    assert_keys(&empty, &ANALYTICS_KEYS);
    assert_eq!(empty["gated"], true);
    assert_eq!(empty["available"], false);
    assert_eq!(empty["reported_facilities"], 0);
    assert_eq!(empty["energy_metrics"], json!([]));
    assert_eq!(empty["context_metrics"], json!([]));
    assert_eq!(empty["by_country"], json!([]));
    assert_eq!(empty["by_source"], json!([]));
    assert_eq!(empty["notices"], json!([ENERGY_EMPTY_NOTICE]));

    let fixtures = seed(&pool).await;
    let ok_response = get(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(ok_response.status(), StatusCode::OK);
    assert_eq!(
        ok_response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let ok_body = common::body_json(ok_response).await;
    assert_no_facility_context_forbidden(&ok_body);

    for uri in [
        format!("{}?as_of=2026-12-01", detail_uri(fixtures.facility_pl)),
        format!("{ANALYTICS}?as_of=2026-12-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{uri}"
        );
    }

    for (uri, expected_fragment) in [
        (format!("{ANALYTICS}?country=POL"), "two-letter"),
        (format!("{ANALYTICS}?country=P1"), "two-letter"),
        (format!("{ANALYTICS}?metric=NOPE"), "metric must be one of"),
        (
            format!("{ANALYTICS}?metric=AVERAGE"),
            "metric must be one of",
        ),
        (
            format!("{ANALYTICS}?metric=EU_EED_DC_REPORTING"),
            "metric must be one of",
        ),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(expected_fragment),
            "{uri}: expected {expected_fragment:?} in {message:?}"
        );
    }

    // Lowercase/whitespace metric values normalize to the allowlist.
    for metric in [
        "pue",
        "IT_POWER_KW",
        "water_risk",
        "POWER_PLANT_PROXIMITY",
        "occupancy_pct",
        "GRID_PROXIMITY",
    ] {
        let body = get_json(&app, &format!("{ANALYTICS}?metric={metric}"), &jar, IP).await;
        assert_no_facility_context_forbidden(&body);
    }

    // Invalid numeric path parameters fail as 400; missing/inactive are 404.
    for uri in [
        format!("{FACILITIES}/not-a-number"),
        detail_uri(0),
        detail_uri(-1),
    ] {
        let response = get(&app, &uri, &jar, IP).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_detail_energy_context_attributions_and_exact_notices(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-detail-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_no_facility_context_forbidden(&body);
    assert_keys(&body, &DETAIL_KEYS);

    let facility = &body["facility"];
    assert_keys(facility, &FACILITY_KEYS);
    assert_eq!(facility["id"], fixtures.facility_pl);
    assert_eq!(facility["name"], "Testowy Obiekt PL");
    assert_eq!(facility["country_code"], "PL");
    assert_eq!(facility["city_name"], "Testowo");
    assert_eq!(facility["operator_name"], Value::Null);
    assert_eq!(facility["facility_type"], "DATACENTER");
    assert_eq!(facility["status"], "ACTIVE");
    assert_eq!(facility["location_precision"], "EXACT_PUBLIC");
    assert_eq!(facility["source_key"], "PEERINGDB");
    assert!(approx(&facility["lat"], 52.0));
    assert!(approx(&facility["lon"], 21.0));

    let energy = body["energy"].as_array().expect("energy");
    assert_eq!(energy.len(), 7, "{energy:?}");
    for row in energy {
        assert_keys(row, &ENERGY_KEYS);
    }
    // Deterministic order: metric ASC, period_year DESC, source_key ASC.
    let order: Vec<(&str, i64, &str)> = energy
        .iter()
        .map(|row| {
            (
                row["metric"].as_str().expect("metric"),
                row["period_year"].as_i64().expect("period_year"),
                row["source_key"].as_str().expect("source_key"),
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![
            ("IT_POWER_KW", 2024, ENERGY_SOURCE),
            ("IT_POWER_KW", 2023, ENERGY_SOURCE),
            ("PUE", 2024, ENERGY_SOURCE),
            ("PUE", 2024, ENERGY_SOURCE_ALT),
            ("PUE", 2023, ENERGY_SOURCE),
            ("REF", 2024, ENERGY_SOURCE_UNKNOWN_META),
            ("WATER_M3_YEAR", 2024, ENERGY_SOURCE_ALT),
        ]
    );
    let first = &energy[0];
    assert!(approx(&first["value"], 500.0));
    assert_eq!(first["unit"], "kW");
    assert_eq!(first["provenance"], "SOURCE");
    assert_eq!(
        first["source_url"],
        "https://example.test/disclosures/pl-power-2024"
    );
    let self_reported = &energy[1];
    assert!(approx(&self_reported["value"], 450.0));
    assert_eq!(self_reported["provenance"], "SELF_REPORTED");
    assert_eq!(self_reported["source_url"], Value::Null);
    let operator_disclosure = &energy[4];
    assert!(approx(&operator_disclosure["value"], 1.5));
    assert_eq!(operator_disclosure["unit"], "ratio");
    assert_eq!(operator_disclosure["provenance"], "OPERATOR_DISCLOSURE");
    assert_eq!(
        operator_disclosure["source_url"],
        "https://example.test/disclosures/pl-pue-2023"
    );
    assert_eq!(energy[3]["provenance"], "SELF_REPORTED");
    assert_eq!(energy[3]["source_url"], Value::Null);
    assert_eq!(energy[5]["source_url"], Value::Null);
    assert_eq!(energy[6]["unit"], "m3");
    assert_eq!(energy[6]["value"], 12000.0);

    // Inactive rows and rows under pending/approved-disabled sources are not
    // present (e.g. hidden EU_EED PUE 1.05 or GLOBAL_ENERGY_MONITOR 999 kW).
    let serialized_energy = serde_json::to_string(energy).expect("serialize energy");
    for hidden in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "999",
        "1.05",
        "1.25",
        "1.3",
    ] {
        assert!(
            !serialized_energy.contains(hidden),
            "hidden energy {hidden} leaked: {serialized_energy}"
        );
    }

    let context = body["context"].as_array().expect("context");
    assert_eq!(context.len(), 5, "{context:?}");
    for row in context {
        assert_keys(row, &CONTEXT_KEYS);
    }
    let context_types: Vec<&str> = context
        .iter()
        .map(|row| row["context_type"].as_str().expect("context_type"))
        .collect();
    assert_eq!(
        context_types,
        vec![
            "GRID_PROXIMITY",
            "POWER_PLANT_PROXIMITY",
            "SOLAR_PVOUT",
            "WATER_RISK",
            "WIND_POWER_DENSITY",
        ]
    );
    let grid = &context[0];
    assert!(approx(&grid["value"], 1.2));
    assert_eq!(grid["unit"], "km");
    assert_eq!(grid["period_year"], 2024);
    assert_eq!(grid["provenance"], "DERIVED");
    assert_eq!(grid["source_key"], "OSM");
    let power = &context[1];
    assert!(approx(&power["value"], 8.4));
    assert_eq!(power["unit"], "km");
    assert_eq!(power["period_year"], 2021);
    assert_eq!(power["provenance"], "DERIVED");
    assert_eq!(power["source_key"], "WRI_POWER_PLANTS");
    assert!(approx(&context[2]["value"], 3.2));
    assert_eq!(context[2]["unit"], "kWh/kWp/day");
    assert_eq!(context[2]["source_key"], "GLOBAL_SOLAR_ATLAS");
    assert!(approx(&context[3]["value"], 2.1));
    assert_eq!(context[3]["unit"], "score");
    assert_eq!(context[3]["source_key"], "WRI_AQUEDUCT");
    assert!(approx(&context[4]["value"], 420.0));
    assert_eq!(context[4]["unit"], "W/m2");
    assert_eq!(context[4]["source_key"], "GLOBAL_WIND_ATLAS");
    let serialized_context = serde_json::to_string(context).expect("serialize context");
    for hidden in ["ENTSOE_TRANSPARENCY", "NLR_ESIF_BENCHMARKS", "9.9"] {
        assert!(
            !serialized_context.contains(hidden),
            "hidden context {hidden} leaked: {serialized_context}"
        );
    }

    assert_eq!(
        body["notices"],
        json!([OSM_GRID_NOTICE, WRI_POWER_PLANT_NOTICE])
    );

    let attributions = body["attributions"].as_array().expect("attributions");
    for row in attributions {
        assert_keys(row, &ATTRIBUTION_KEYS);
    }
    let attribution_keys: Vec<&str> = attributions
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    assert_eq!(
        attribution_keys,
        vec![
            "GLOBAL_SOLAR_ATLAS",
            "GLOBAL_WIND_ATLAS",
            "OSM",
            "PEERINGDB",
            ENERGY_SOURCE,
            ENERGY_SOURCE_ALT,
            ENERGY_SOURCE_UNKNOWN_META,
            "WRI_AQUEDUCT",
            "WRI_POWER_PLANTS",
        ]
    );
    let test_attr = row_for(attributions, "source_key", ENERGY_SOURCE);
    assert_eq!(test_attr["license"], "Test disclosure licence");
    assert_eq!(
        test_attr["attribution"],
        "Synthetic test energy disclosure attribution"
    );
    assert_eq!(test_attr["terms_url"], "https://example.test/terms");
    let unknown_attr = row_for(attributions, "source_key", ENERGY_SOURCE_UNKNOWN_META);
    assert_eq!(unknown_attr["license"], Value::Null);
    assert_eq!(unknown_attr["attribution"], Value::Null);
    assert_eq!(unknown_attr["terms_url"], Value::Null);
    let osm_attr = row_for(attributions, "source_key", "OSM");
    assert_eq!(osm_attr["license"], "ODbL-1.0");
    assert!(
        osm_attr["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("OpenStreetMap"))
    );
    assert_eq!(
        osm_attr["terms_url"],
        "https://www.openstreetmap.org/copyright"
    );
    let power_attr = row_for(attributions, "source_key", "WRI_POWER_PLANTS");
    assert!(
        power_attr["license"]
            .as_str()
            .is_some_and(|value| value.contains("CC BY 4.0"))
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_detail_empty_energy_null_metadata_notices_and_404(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-empty-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    // OSM facility with no energy/context rows: no fabricated values, exact
    // empty-energy notice and OSM attribution only.
    let fr = get_json(&app, &detail_uri(fixtures.facility_fr), &jar, IP).await;
    assert_no_facility_context_forbidden(&fr);
    assert_keys(&fr, &DETAIL_KEYS);
    assert_eq!(fr["facility"]["id"], fixtures.facility_fr);
    assert_eq!(fr["facility"]["source_key"], "OSM");
    assert_eq!(fr["facility"]["city_name"], Value::Null);
    assert_eq!(fr["energy"], json!([]));
    assert_eq!(fr["context"], json!([]));
    assert_eq!(fr["notices"], json!([ENERGY_EMPTY_NOTICE]));
    let fr_attrs = fr["attributions"].as_array().expect("attributions");
    assert_eq!(fr_attrs.len(), 1);
    assert_eq!(fr_attrs[0]["source_key"], "OSM");

    // Adding only POWER_PLANT_PROXIMITY yields the no-energy notice followed
    // by the exact WRI GPPD context notice (no OSM grid notice).
    insert_context(
        &pool,
        fixtures.facility_fr,
        "WRI_POWER_PLANTS",
        "POWER_PLANT_PROXIMITY",
        5.5,
        "km",
        Some(2021),
        "DERIVED",
        true,
    )
    .await;
    let fr_power = get_json(&app, &detail_uri(fixtures.facility_fr), &jar, IP).await;
    assert_eq!(fr_power["energy"], json!([]));
    assert_eq!(fr_power["context"].as_array().expect("context").len(), 1);
    assert_eq!(
        fr_power["notices"],
        json!([ENERGY_EMPTY_NOTICE, WRI_POWER_PLANT_NOTICE])
    );

    // A context row with NULL period_year keeps null in detail and yields a
    // NULL SQL period_max for a metric group containing only null years.
    insert_context(
        &pool,
        fixtures.facility_fr,
        "WRI_AQUEDUCT",
        "WATER_RISK",
        1.5,
        "score",
        None,
        "SOURCE",
        true,
    )
    .await;
    let fr_water = get_json(
        &app,
        &format!("{ANALYTICS}?country=FR&metric=WATER_RISK"),
        &jar,
        IP,
    )
    .await;
    assert_no_facility_context_forbidden(&fr_water);
    assert_eq!(fr_water["available"], true);
    assert_eq!(fr_water["gated"], false);
    assert_eq!(fr_water["reported_facilities"], 1);
    assert_eq!(fr_water["energy_metrics"], json!([]));
    let fr_water_metric = &fr_water["context_metrics"][0];
    assert_eq!(fr_water_metric["metric"], "WATER_RISK");
    assert_eq!(fr_water_metric["count"], 1);
    assert_eq!(fr_water_metric["period_max"], Value::Null);
    assert!(approx(&fr_water_metric["median"], 1.5));
    let fr_water_detail = get_json(&app, &detail_uri(fixtures.facility_fr), &jar, IP).await;
    assert_eq!(fr_water_detail["energy"], json!([]));
    assert_eq!(
        fr_water_detail["context"]
            .as_array()
            .expect("context")
            .len(),
        2
    );
    assert_eq!(fr_water_detail["context"][1]["context_type"], "WATER_RISK");
    assert_eq!(fr_water_detail["context"][1]["period_year"], Value::Null);
    assert_eq!(
        fr_water_detail["notices"],
        json!([ENERGY_EMPTY_NOTICE, WRI_POWER_PLANT_NOTICE])
    );

    // DE has energy, GRID_PROXIMITY and WATER_RISK rows (one with NULL year).
    let de = get_json(&app, &detail_uri(fixtures.facility_de), &jar, IP).await;
    assert_no_facility_context_forbidden(&de);
    assert_eq!(de["energy"].as_array().expect("energy").len(), 2);
    let de_context = de["context"].as_array().expect("context");
    assert_eq!(de_context.len(), 3);
    assert_eq!(de_context[2]["context_type"], "WATER_RISK");
    assert!(approx(&de_context[2]["value"], 2.5));
    assert_eq!(de_context[2]["period_year"], Value::Null);
    assert_eq!(de["notices"], json!([OSM_GRID_NOTICE]));

    // Inactive and missing facilities are 404.
    for id in [fixtures.inactive_facility, 9_999_999] {
        let (status, error) = get_error(&app, &detail_uri(id), &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "id={id}");
        assert_eq!(error["error"]["code"], "not_found", "id={id}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_detail_caps_energy_at_100_and_context_at_50(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-caps-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    for year in 2000..=2054 {
        insert_energy(
            &pool,
            fixtures.facility_fr,
            ENERGY_SOURCE_ALT,
            "IT_POWER_KW",
            100.0 + f64::from(year - 2000),
            "kW",
            year,
            "SOURCE",
            None,
            true,
        )
        .await;
        insert_energy(
            &pool,
            fixtures.facility_fr,
            ENERGY_SOURCE_ALT,
            "TOTAL_POWER_MW",
            1.0 + f64::from(year - 2000) / 100.0,
            "MW",
            year,
            "SOURCE",
            None,
            true,
        )
        .await;
        insert_context(
            &pool,
            fixtures.facility_fr,
            "WRI_AQUEDUCT",
            "WATER_RISK",
            1.0 + f64::from(year - 2000) / 10.0,
            "score",
            Some(year),
            "SOURCE",
            true,
        )
        .await;
    }

    let body = get_json(&app, &detail_uri(fixtures.facility_fr), &jar, IP).await;
    assert_no_facility_context_forbidden(&body);
    let energy = body["energy"].as_array().expect("energy");
    assert_eq!(energy.len(), 100);
    for (index, row) in energy.iter().enumerate() {
        if index < 55 {
            assert_eq!(row["metric"], "IT_POWER_KW", "index={index}");
            assert_eq!(row["period_year"], 2054 - index as i64, "index={index}");
        } else {
            assert_eq!(row["metric"], "TOTAL_POWER_MW", "index={index}");
            let expected_year = 2054 - (index as i64 - 55);
            assert_eq!(row["period_year"], expected_year, "index={index}");
        }
    }
    assert_eq!(energy[0]["period_year"], 2054);
    assert_eq!(energy[99]["metric"], "TOTAL_POWER_MW");
    assert_eq!(energy[99]["period_year"], 2010);

    let context = body["context"].as_array().expect("context");
    assert_eq!(context.len(), 50);
    for (index, row) in context.iter().enumerate() {
        assert_eq!(row["context_type"], "WATER_RISK", "index={index}");
        assert_eq!(row["period_year"], 2054 - index as i64, "index={index}");
    }
    assert_eq!(context[0]["period_year"], 2054);
    assert_eq!(context[49]["period_year"], 2005);
    assert_eq!(body["notices"], json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_depth_analytics_aggregates_filters_and_sources(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-analytics-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_facility_context_forbidden(&body);
    assert_keys(&body, &ANALYTICS_KEYS);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);
    assert_eq!(body["available"], true);
    assert_eq!(body["reported_facilities"], 2);
    assert_eq!(
        body["notices"],
        json!([OSM_GRID_NOTICE, WRI_POWER_PLANT_NOTICE])
    );
    let serialized = serde_json::to_string(&body).expect("serialize analytics");
    for forbidden in ["\"average\"", "\"avg\"", "\"mean\""] {
        assert!(
            !serialized.contains(forbidden),
            "unweighted average key {forbidden} must not appear: {serialized}"
        );
    }
    for hidden in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
    ] {
        assert!(
            !serialized.contains(hidden),
            "hidden source {hidden} leaked: {serialized}"
        );
    }

    let energy_metrics = body["energy_metrics"].as_array().expect("energy_metrics");
    for row in energy_metrics {
        assert_keys(row, &METRIC_KEYS);
        for breakdown in row["source_breakdown"].as_array().expect("breakdown") {
            assert_keys(breakdown, &BREAKDOWN_KEYS);
        }
    }
    assert_eq!(
        energy_metrics
            .iter()
            .map(|row| row["metric"].as_str().expect("metric"))
            .collect::<Vec<_>>(),
        vec!["IT_POWER_KW", "PUE", "REF", "WATER_M3_YEAR"]
    );

    let it_power = metric_row(energy_metrics, "IT_POWER_KW");
    assert_eq!(it_power["unit"], "kW");
    assert_eq!(it_power["count"], 3);
    assert!(approx(&it_power["min"], 300.0));
    assert!(approx(&it_power["median"], 450.0));
    assert!(approx(&it_power["max"], 500.0));
    assert_eq!(it_power["period_max"], 2024);
    assert_eq!(
        it_power["source_breakdown"].as_array().expect("len").len(),
        1
    );
    assert_eq!(breakdown_row(it_power, ENERGY_SOURCE)["count"], 3);

    let pue = metric_row(energy_metrics, "PUE");
    assert_eq!(pue["unit"], "ratio");
    assert_eq!(pue["count"], 4);
    assert!(approx(&pue["min"], 1.2));
    assert!(approx(&pue["median"], 1.45));
    assert!(approx(&pue["max"], 1.6));
    assert_eq!(pue["period_max"], 2024);
    let pue_breakdown = pue["source_breakdown"].as_array().expect("breakdown");
    assert_eq!(
        pue_breakdown
            .iter()
            .map(|row| row["source_key"].as_str().expect("source"))
            .collect::<Vec<_>>(),
        vec![ENERGY_SOURCE, ENERGY_SOURCE_ALT]
    );
    assert_eq!(breakdown_row(pue, ENERGY_SOURCE)["count"], 3);
    assert_eq!(breakdown_row(pue, ENERGY_SOURCE_ALT)["count"], 1);

    let refer = metric_row(energy_metrics, "REF");
    assert_eq!(refer["unit"], "ratio");
    assert_eq!(refer["count"], 1);
    assert!(approx(&refer["min"], 0.5));
    assert!(approx(&refer["median"], 0.5));
    assert!(approx(&refer["max"], 0.5));
    assert_eq!(refer["period_max"], 2024);
    assert_eq!(breakdown_row(refer, ENERGY_SOURCE_UNKNOWN_META)["count"], 1);

    let water = metric_row(energy_metrics, "WATER_M3_YEAR");
    assert_eq!(water["unit"], "m3");
    assert_eq!(water["count"], 1);
    assert!(approx(&water["min"], 12000.0));
    assert!(approx(&water["median"], 12000.0));
    assert!(approx(&water["max"], 12000.0));
    assert_eq!(water["period_max"], 2024);
    assert_eq!(breakdown_row(water, ENERGY_SOURCE_ALT)["count"], 1);

    let context_metrics = body["context_metrics"].as_array().expect("context_metrics");
    for row in context_metrics {
        assert_keys(row, &METRIC_KEYS);
        for breakdown in row["source_breakdown"].as_array().expect("breakdown") {
            assert_keys(breakdown, &BREAKDOWN_KEYS);
        }
    }
    assert_eq!(
        context_metrics
            .iter()
            .map(|row| row["metric"].as_str().expect("metric"))
            .collect::<Vec<_>>(),
        vec![
            "GRID_PROXIMITY",
            "POWER_PLANT_PROXIMITY",
            "SOLAR_PVOUT",
            "WATER_RISK",
            "WIND_POWER_DENSITY",
        ]
    );

    let grid = metric_row(context_metrics, "GRID_PROXIMITY");
    assert_eq!(grid["unit"], "km");
    assert_eq!(grid["count"], 2);
    assert!(approx(&grid["min"], 1.2));
    assert!(approx(&grid["median"], 1.6));
    assert!(approx(&grid["max"], 2.0));
    assert_eq!(grid["period_max"], 2024);
    assert_eq!(breakdown_row(grid, "OSM")["count"], 2);

    let power = metric_row(context_metrics, "POWER_PLANT_PROXIMITY");
    assert_eq!(power["unit"], "km");
    assert_eq!(power["count"], 1);
    assert!(approx(&power["min"], 8.4));
    assert!(approx(&power["median"], 8.4));
    assert!(approx(&power["max"], 8.4));
    assert_eq!(power["period_max"], 2021);
    assert_eq!(breakdown_row(power, "WRI_POWER_PLANTS")["count"], 1);

    let solar = metric_row(context_metrics, "SOLAR_PVOUT");
    assert_eq!(solar["unit"], "kWh/kWp/day");
    assert_eq!(solar["count"], 1);
    assert!(approx(&solar["min"], 3.2));
    assert_eq!(solar["period_max"], 2024);
    assert_eq!(breakdown_row(solar, "GLOBAL_SOLAR_ATLAS")["count"], 1);

    let water_risk = metric_row(context_metrics, "WATER_RISK");
    assert_eq!(water_risk["unit"], "score");
    assert_eq!(water_risk["count"], 3);
    assert!(approx(&water_risk["min"], 2.1));
    assert!(approx(&water_risk["median"], 2.5));
    assert!(approx(&water_risk["max"], 3.0));
    assert_eq!(water_risk["period_max"], 2024);
    assert_eq!(breakdown_row(water_risk, "WRI_AQUEDUCT")["count"], 3);

    let wind = metric_row(context_metrics, "WIND_POWER_DENSITY");
    assert_eq!(wind["unit"], "W/m2");
    assert_eq!(wind["count"], 1);
    assert!(approx(&wind["min"], 420.0));
    assert_eq!(wind["period_max"], 2024);
    assert_eq!(breakdown_row(wind, "GLOBAL_WIND_ATLAS")["count"], 1);

    let by_country = body["by_country"].as_array().expect("by_country");
    for row in by_country {
        assert_keys(row, &COUNTRY_KEYS);
    }
    assert_eq!(
        by_country
            .iter()
            .map(|row| row["country_code"].as_str().expect("country"))
            .collect::<Vec<_>>(),
        vec!["DE", "PL"]
    );
    let de_country = row_for(by_country, "country_code", "DE");
    assert_eq!(de_country["country_name_pl"], "Niemcy");
    assert_eq!(de_country["reported_facilities"], 1);
    assert_eq!(de_country["energy_values"], 2);
    assert_eq!(de_country["context_values"], 3);
    let pl_country = row_for(by_country, "country_code", "PL");
    assert_eq!(pl_country["country_name_pl"], "Polska");
    assert_eq!(pl_country["reported_facilities"], 1);
    assert_eq!(pl_country["energy_values"], 7);
    assert_eq!(pl_country["context_values"], 5);

    let by_source = body["by_source"].as_array().expect("by_source");
    for row in by_source {
        assert_keys(row, &SOURCE_KEYS);
    }
    assert_eq!(
        by_source
            .iter()
            .map(|row| row["source_key"].as_str().expect("source"))
            .collect::<Vec<_>>(),
        vec![
            "GLOBAL_SOLAR_ATLAS",
            "GLOBAL_WIND_ATLAS",
            "OSM",
            ENERGY_SOURCE,
            ENERGY_SOURCE_ALT,
            ENERGY_SOURCE_UNKNOWN_META,
            "WRI_AQUEDUCT",
            "WRI_POWER_PLANTS",
        ]
    );
    for (source_key, energy_values, context_values) in [
        ("GLOBAL_SOLAR_ATLAS", 0, 1),
        ("GLOBAL_WIND_ATLAS", 0, 1),
        ("OSM", 0, 2),
        (ENERGY_SOURCE, 6, 0),
        (ENERGY_SOURCE_ALT, 2, 0),
        (ENERGY_SOURCE_UNKNOWN_META, 1, 0),
        ("WRI_AQUEDUCT", 0, 3),
        ("WRI_POWER_PLANTS", 0, 1),
    ] {
        let row = row_for(by_source, "source_key", source_key);
        assert_eq!(row["energy_values"], energy_values, "{source_key}");
        assert_eq!(row["context_values"], context_values, "{source_key}");
        assert_eq!(row["data_available"], true, "{source_key}");
    }

    // Country filter narrows every aggregate and notices, keeping OSM note
    // only (DE has no power plant proximity row).
    let de = get_json(&app, &format!("{ANALYTICS}?country=de"), &jar, IP).await;
    assert_no_facility_context_forbidden(&de);
    assert_eq!(de["available"], true);
    assert_eq!(de["gated"], false);
    assert_eq!(de["reported_facilities"], 1);
    assert_eq!(de["notices"], json!([OSM_GRID_NOTICE]));
    let de_energy = de["energy_metrics"].as_array().expect("energy");
    assert_eq!(
        de_energy
            .iter()
            .map(|row| row["metric"].as_str().expect("metric"))
            .collect::<Vec<_>>(),
        vec!["IT_POWER_KW", "PUE"]
    );
    let de_pue = metric_row(de_energy, "PUE");
    assert_eq!(de_pue["count"], 1);
    assert!(approx(&de_pue["min"], 1.2));
    assert!(approx(&de_pue["median"], 1.2));
    assert!(approx(&de_pue["max"], 1.2));
    let de_context = de["context_metrics"].as_array().expect("context");
    assert_eq!(
        de_context
            .iter()
            .map(|row| row["metric"].as_str().expect("metric"))
            .collect::<Vec<_>>(),
        vec!["GRID_PROXIMITY", "WATER_RISK"]
    );
    let de_water = metric_row(de_context, "WATER_RISK");
    assert_eq!(de_water["count"], 2);
    assert!(approx(&de_water["min"], 2.5));
    assert!(approx(&de_water["median"], 2.75));
    assert!(approx(&de_water["max"], 3.0));
    assert_eq!(de_water["period_max"], 2024);
    let de_country = row_for(
        de["by_country"].as_array().expect("by_country"),
        "country_code",
        "DE",
    );
    assert_eq!(de_country["energy_values"], 2);
    assert_eq!(de_country["context_values"], 3);
    assert_eq!(
        de["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("source"))
            .collect::<Vec<_>>(),
        vec!["OSM", ENERGY_SOURCE, "WRI_AQUEDUCT"]
    );

    // Metric filter: energy metric only, context list empty.
    let pue_only = get_json(&app, &format!("{ANALYTICS}?metric=pue"), &jar, IP).await;
    assert_no_facility_context_forbidden(&pue_only);
    assert_eq!(pue_only["reported_facilities"], 2);
    assert_eq!(
        pue_only["energy_metrics"].as_array().expect("energy").len(),
        1
    );
    assert_eq!(pue_only["energy_metrics"][0]["metric"], "PUE");
    assert_eq!(pue_only["energy_metrics"][0]["count"], 4);
    assert_eq!(pue_only["context_metrics"], json!([]));
    assert_eq!(pue_only["notices"], json!([]));
    let pue_sources = pue_only["by_source"].as_array().expect("by_source");
    assert_eq!(
        pue_sources
            .iter()
            .map(|row| row["source_key"].as_str().expect("source"))
            .collect::<Vec<_>>(),
        vec![ENERGY_SOURCE, ENERGY_SOURCE_ALT]
    );
    let pue_pl = row_for(
        pue_only["by_country"].as_array().expect("by_country"),
        "country_code",
        "PL",
    );
    assert_eq!(pue_pl["energy_values"], 3);
    assert_eq!(pue_pl["context_values"], 0);

    // Metric filter: context type only, energy list empty and no grid/power
    // notices.
    let water_only = get_json(&app, &format!("{ANALYTICS}?metric=WATER_RISK"), &jar, IP).await;
    assert_no_facility_context_forbidden(&water_only);
    assert_eq!(water_only["reported_facilities"], 2);
    assert_eq!(water_only["energy_metrics"], json!([]));
    let water_context = water_only["context_metrics"].as_array().expect("context");
    assert_eq!(water_context.len(), 1);
    assert_eq!(water_context[0]["metric"], "WATER_RISK");
    assert_eq!(water_context[0]["count"], 3);
    assert!(approx(&water_context[0]["median"], 2.5));
    assert_eq!(water_only["notices"], json!([ENERGY_EMPTY_NOTICE]));
    assert_eq!(
        water_only["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| (
                row["source_key"].as_str().expect("source"),
                row["energy_values"].as_i64().expect("energy"),
                row["context_values"].as_i64().expect("context")
            ))
            .collect::<Vec<_>>(),
        vec![("WRI_AQUEDUCT", 0, 3)]
    );

    // Unknown valid ISO2 returns empty aggregates while remaining available.
    let empty = get_json(&app, &format!("{ANALYTICS}?country=ZZ"), &jar, IP).await;
    assert_no_facility_context_forbidden(&empty);
    assert_eq!(empty["available"], true);
    assert_eq!(empty["gated"], false);
    assert_eq!(empty["reported_facilities"], 0);
    assert_eq!(empty["energy_metrics"], json!([]));
    assert_eq!(empty["context_metrics"], json!([]));
    assert_eq!(empty["by_country"], json!([]));
    assert_eq!(empty["by_source"], json!([]));
    assert_eq!(empty["notices"], json!([ENERGY_EMPTY_NOTICE]));

    // Source endpoint counts include active energy/context rows.
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_facility_context_forbidden(&sources);
    let source_rows = sources["sources"].as_array().expect("sources");
    let source = |key: &str| {
        source_rows
            .iter()
            .find(|row| row["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}"))
    };
    let energy_source_row = source(ENERGY_SOURCE);
    assert_eq!(energy_source_row["data_available"], true);
    assert!(
        energy_source_row["record_count"]
            .as_i64()
            .is_some_and(|count| count >= 6)
    );
    let wri_row = source("WRI_AQUEDUCT");
    assert_eq!(wri_row["data_available"], true);
    assert!(
        wri_row["record_count"]
            .as_i64()
            .is_some_and(|count| count >= 3)
    );
    for key in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
    ] {
        assert_eq!(
            source(key)["data_available"],
            false,
            "hidden source {key} must not report data_available"
        );
    }
    assert!(fixtures.facility_pl > 0);
}
